use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::process::{Child, Command};
use uuid::Uuid;

use crate::error::AppError;
use crate::rclone::api::RcloneApi;
use crate::settings::RcloneSource;

pub struct RcloneSidecar {
    pub port: u16,
    pub user: String,
    pub pass: String,
    child: Child,
}

fn binary_name() -> &'static str {
    if cfg!(windows) {
        "rclone.exe"
    } else {
        "rclone"
    }
}

fn exe_dir() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

/// Candidate locations for an app-bundled rclone inside `dir`.
/// Tauri externalBin may be installed under the plain name or the
/// target-triple-suffixed name depending on platform/bundler.
fn bundled_exe_dir_candidates(dir: &Path) -> [PathBuf; 3] {
    [
        dir.join(binary_name()),
        dir.join(format!("rclone-{}", target_triple())),
        dir.join(format!("rclone-{}.exe", target_triple())),
    ]
}

/// First app-bundled rclone in the executable directory, if any.
pub fn find_bundled_in_exe_dir() -> Option<PathBuf> {
    let dir = exe_dir()?;
    bundled_exe_dir_candidates(&dir)
        .into_iter()
        .find(|c| c.is_file())
}

pub fn sidecar_path() -> Option<PathBuf> {
    if let Some(found) = find_bundled_in_exe_dir() {
        return Some(found);
    }
    // fall back to the plain name so callers can report a useful path
    Some(exe_dir()?.join(binary_name()))
}

/// Directory holding verified user-updated copies of app-bundled rclone.
/// Lives in app data so read-only app installs can still receive updates.
pub const BUNDLED_UPDATE_DIR: &str = "rclone-updates";

pub fn bundled_shadow_dir(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join(BUNDLED_UPDATE_DIR)
}

pub fn shadow_binary_path(app_data_dir: &Path) -> PathBuf {
    bundled_shadow_dir(app_data_dir).join(binary_name())
}

pub fn shadow_binary_backup_path(app_data_dir: &Path) -> PathBuf {
    bundled_shadow_dir(app_data_dir).join(format!("{}.old", binary_name()))
}

/// Find which bundled rclone would run, preferring a verified app-data
/// user-updated copy over the app-shipped sidecar. `sidecar_path()` itself
/// keeps its original exe-dir-only meaning for compatibility.
pub fn resolve_bundled_binary(app_data_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(app_data_dir) = app_data_dir {
        let shadow = shadow_binary_path(app_data_dir);
        if shadow.is_file() {
            return Some(shadow);
        }
    }
    find_bundled_in_exe_dir()
}

fn find_on_path(binary: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.is_file()
        && std::fs::metadata(path)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

fn resolve_custom_binary(custom_path: &str) -> Option<PathBuf> {
    let trimmed = custom_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = PathBuf::from(trimmed);
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

/// Resolve which rclone binary should run. `None` means "not found";
/// callers choose a clear error (or, for Bundled only, first-run download).
/// Never silently substitute one source for another.
pub fn resolve_binary(
    source: RcloneSource,
    custom_path: &str,
    app_data_dir: Option<&Path>,
) -> Option<PathBuf> {
    match source {
        RcloneSource::Bundled => resolve_bundled_binary(app_data_dir),
        RcloneSource::System => find_on_path(binary_name()),
        RcloneSource::Custom => resolve_custom_binary(custom_path),
    }
}

fn target_triple() -> &'static str {
    if cfg!(target_os = "windows") {
        "x86_64-pc-windows-msvc"
    } else {
        "x86_64-unknown-linux-gnu"
    }
}

fn free_port() -> Result<u16, AppError> {
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|listener| listener.local_addr())
        .map(|addr| addr.port())
        .map_err(|_| AppError::Sidecar("cannot allocate loopback port".to_string()))
}

#[cfg(test)]
pub fn binary_exists() -> bool {
    find_bundled_in_exe_dir().is_some()
}

const FALLBACK_RCLONE_VERSION: &str = "v1.75.0";
const RCLONE_DOWNLOAD_BASE: &str = "https://downloads.rclone.org";

/// Progress reporter passed to sidecar spawn: receives short, human-readable
/// status messages (e.g. first-run download progress) which the supervisor
/// surfaces as `sidecar:status` events.
pub type SpawnProgress<'a> = &'a (dyn Fn(&str) + Send + Sync + 'a);

/// HTTP client for the first-run rclone download. Bounded connect and total
/// timeouts so a stalled mirror cannot hang startup indefinitely.
fn download_client() -> Result<reqwest::blocking::Client, AppError> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|error| {
            AppError::Sidecar(format!("cannot build the rclone download client: {error}"))
        })
}

/// Extracts the expected hash for `asset` from a `SHA256SUMS` body
/// (`<hash>  <asset>`, whitespace separated).
fn find_checksum<'a>(sums: &'a str, asset: &str) -> Option<&'a str> {
    sums.lines()
        .find(|line| line.split_whitespace().nth(1) == Some(asset))
        .and_then(|line| line.split_whitespace().next())
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Returns the triple-suffixed binary filename for the current target.
pub fn target_binary_name() -> String {
    if cfg!(windows) {
        format!("rclone-{}.exe", target_triple())
    } else {
        format!("rclone-{}", target_triple())
    }
}

/// Directory where the sidecar binary is expected to live.
pub fn sidecar_dir() -> Option<PathBuf> {
    sidecar_path()?.parent().map(PathBuf::from)
}

/// Parses the latest rclone version tag from `version.txt` output
/// (e.g. "rclone v1.75.2" -> "v1.75.2").
pub fn parse_version_tag(body: &str) -> Option<String> {
    for line in body.lines() {
        for token in line.split_whitespace() {
            if token.starts_with('v')
                && token
                    .chars()
                    .nth(1)
                    .map(|c| c.is_ascii_digit())
                    .unwrap_or(false)
            {
                return Some(token.to_string());
            }
        }
    }
    None
}

/// Builds the (zip asset name, inner path within the zip) for a given tag.
pub fn download_asset(tag: &str) -> (String, String) {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "amd64",
        "arm" => "arm",
        "x86" | "i386" | "i686" => "386",
        _ => "amd64",
    };
    let platform = if cfg!(windows) {
        format!("windows-{arch}")
    } else if cfg!(target_os = "macos") {
        format!("osx-{arch}")
    } else {
        format!("linux-{arch}")
    };
    let inner_binary = if cfg!(windows) {
        "rclone.exe"
    } else {
        "rclone"
    };
    let asset = format!("rclone-{tag}-{platform}.zip");
    let inner = format!("rclone-{tag}-{platform}/{inner_binary}");
    (asset, inner)
}

/// Downloads the official rclone binary on first run when it is missing.
/// Returns the path to the downloaded binary.
pub fn download_rclone_binary(progress: SpawnProgress<'_>) -> Result<PathBuf, AppError> {
    let client = download_client()?;

    let dir = sidecar_dir()
        .ok_or_else(|| AppError::Sidecar("cannot determine sidecar directory".to_string()))?;
    std::fs::create_dir_all(&dir)
        .map_err(|error| AppError::Sidecar(format!("cannot create sidecar dir: {error}")))?;

    let target = dir.join(target_binary_name());

    // Resolve the latest version tag.
    let tag = match client
        .get(format!("{RCLONE_DOWNLOAD_BASE}/version.txt"))
        .send()
    {
        Ok(response) => response
            .text()
            .ok()
            .and_then(|body| parse_version_tag(&body))
            .unwrap_or_else(|| FALLBACK_RCLONE_VERSION.to_string()),
        Err(_) => FALLBACK_RCLONE_VERSION.to_string(),
    };

    progress(&format!("downloading rclone {tag}"));
    let (asset, inner) = download_asset(&tag);
    let url = format!("{RCLONE_DOWNLOAD_BASE}/{tag}/{asset}");

    let bytes = client
        .get(&url)
        .send()
        .map_err(|error| AppError::Sidecar(format!("could not download rclone: {error}")))?
        .bytes()
        .map_err(|error| AppError::Sidecar(format!("could not read rclone download: {error}")))?
        .to_vec();

    // Verify the checksum when the SHA256SUMS manifest is reachable. A
    // reachable manifest without an entry for the asset is a hard error; only
    // an unreachable manifest skips verification (best effort, matching the
    // build-time fetch script).
    let manifest = client
        .get(format!("{RCLONE_DOWNLOAD_BASE}/{tag}/SHA256SUMS"))
        .send();
    if let Ok(response) = manifest {
        if response.status().is_success() {
            if let Ok(text) = response.text() {
                let expected = find_checksum(&text, &asset).ok_or_else(|| {
                    AppError::Sidecar(format!("rclone SHA256SUMS has no entry for {asset}"))
                })?;
                let actual = sha256_hex(&bytes);
                if actual != expected {
                    return Err(AppError::Sidecar(format!(
                        "rclone checksum mismatch (expected {expected}, got {actual})"
                    )));
                }
            }
        }
    }

    // Extract the inner binary from the zip.
    let cursor = std::io::Cursor::new(&bytes);
    let mut archive = zip::ZipArchive::new(cursor)
        .map_err(|error| AppError::Sidecar(format!("invalid rclone archive: {error}")))?;
    let mut file = archive.by_name(&inner).map_err(|error| {
        AppError::Sidecar(format!("rclone binary not found in archive: {error}"))
    })?;
    let mut out = std::fs::File::create(&target)
        .map_err(|error| AppError::Sidecar(format!("cannot write rclone binary: {error}")))?;
    std::io::copy(&mut file, &mut out)
        .map_err(|error| AppError::Sidecar(format!("cannot extract rclone binary: {error}")))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755));
    }

    Ok(target)
}

/// Numeric `major.minor.patch` prefix of an rclone tag (`v1.75.2`, `1.75`,
/// `v1.76.0-beta...` -> numeric core only). Callers comparing *stable release
/// checks* normally receive stable `latest`, but current pre-release versions
/// are handled below.
fn numeric_version_parts(tag: &str) -> Option<[u64; 3]> {
    let tag = tag.trim().trim_start_matches('v');
    let core = tag.split(['-', '+']).next().unwrap_or("").trim();
    if core.is_empty() {
        return None;
    }
    let pieces: Vec<&str> = core.split('.').collect();
    if pieces.len() > 3 {
        return None;
    }
    let mut nums = [0u64; 3];
    for (i, piece) in pieces.iter().enumerate() {
        if piece.is_empty() {
            return None;
        }
        nums[i] = piece.parse().ok()?;
    }
    Some(nums)
}

fn is_prerelease(tag: &str) -> bool {
    let tag = tag.trim().trim_start_matches('v');
    let pre = tag.find('-');
    let build = tag.find('+');
    match (pre, build) {
        (Some(pre), Some(build)) => pre < build,
        (Some(_), None) => true,
        _ => false,
    }
}

/// `candidate` is a strictly newer numeric version than `current`; a stable
/// release also supersedes a pre-release with the same numeric core.
/// Unparseable versions are never reported as updates.
pub fn version_gt(candidate: &str, current: &str) -> bool {
    let numeric = match (
        numeric_version_parts(candidate),
        numeric_version_parts(current),
    ) {
        (Some(candidate), Some(current)) => (candidate, current),
        _ => return false,
    };
    numeric.0 > numeric.1
        || (numeric.0 == numeric.1 && !is_prerelease(candidate) && is_prerelease(current))
}

fn fetch_latest_tag_strict(client: &reqwest::blocking::Client) -> Result<String, AppError> {
    let response = client
        .get(format!("{RCLONE_DOWNLOAD_BASE}/version.txt"))
        .send()
        .map_err(|_| AppError::Sidecar("could not check latest rclone version".to_string()))?;
    if !response.status().is_success() {
        return Err(AppError::Sidecar(format!(
            "could not check latest rclone version (HTTP {})",
            response.status()
        )));
    }
    let body = response
        .text()
        .map_err(|_| AppError::Sidecar("could not read latest rclone version".to_string()))?;
    parse_version_tag(&body)
        .ok_or_else(|| AppError::Sidecar("could not parse latest rclone version".to_string()))
}

/// Resolve latest stable rclone tag from official `version.txt`.
/// Strict (unlike legacy first-run's fallback tag): network/parse failures are
/// surfaced to callers instead of reporting a stale version.
pub fn fetch_latest_rclone_tag() -> Result<String, AppError> {
    let client = download_client()?;
    fetch_latest_tag_strict(&client)
}

/// Strictly verified download of latest (or explicitly tagged) stable rclone
/// into the app-data shadow directory. Unlike legacy first-run download,
/// checksum verification is mandatory and any existing shadow is backed up
/// before replacement. Caller must stop an app-owned child first.
pub fn download_latest_rclone_to_shadow(
    app_data_dir: &Path,
    progress: SpawnProgress<'_>,
    tag: Option<String>,
) -> Result<PathBuf, AppError> {
    let client = download_client()?;

    let dir = bundled_shadow_dir(app_data_dir);
    std::fs::create_dir_all(&dir)
        .map_err(|error| AppError::Sidecar(format!("cannot create rclone update dir: {error}")))?;

    let tag = match tag {
        Some(tag) => tag,
        None => fetch_latest_tag_strict(&client)?,
    };
    progress(&format!("downloading rclone {tag}"));

    let (asset, inner) = download_asset(&tag);
    let url = format!("{RCLONE_DOWNLOAD_BASE}/{tag}/{asset}");

    let response = client
        .get(&url)
        .send()
        .map_err(|_| AppError::Sidecar("could not download rclone".to_string()))?;
    if !response.status().is_success() {
        return Err(AppError::Sidecar(format!(
            "could not download rclone (HTTP {})",
            response.status()
        )));
    }
    let bytes = response
        .bytes()
        .map_err(|_| AppError::Sidecar("could not read rclone download".to_string()))?
        .to_vec();

    let sums_response = client
        .get(format!("{RCLONE_DOWNLOAD_BASE}/{tag}/SHA256SUMS"))
        .send()
        .map_err(|_| AppError::Sidecar("could not fetch rclone checksums".to_string()))?;
    if !sums_response.status().is_success() {
        return Err(AppError::Sidecar(format!(
            "could not fetch rclone checksums (HTTP {})",
            sums_response.status()
        )));
    }
    let sums_text = sums_response
        .text()
        .map_err(|_| AppError::Sidecar("could not read rclone checksums".to_string()))?;
    let expected = find_checksum(&sums_text, &asset)
        .ok_or_else(|| AppError::Sidecar(format!("rclone SHA256SUMS has no entry for {asset}")))?;
    let actual = sha256_hex(&bytes);
    if actual != expected {
        return Err(AppError::Sidecar(format!(
            "rclone checksum mismatch (expected {expected}, got {actual})"
        )));
    }

    let target = shadow_binary_path(app_data_dir);
    let backup = shadow_binary_backup_path(app_data_dir);
    let tmp = dir.join(format!(".{}.tmp", binary_name()));
    let _ = std::fs::remove_file(&tmp);

    let extract_result = (|| -> Result<(), AppError> {
        let cursor = std::io::Cursor::new(&bytes);
        let mut archive = zip::ZipArchive::new(cursor)
            .map_err(|error| AppError::Sidecar(format!("invalid rclone archive: {error}")))?;
        let mut file = archive.by_name(&inner).map_err(|error| {
            AppError::Sidecar(format!("rclone binary not found in archive: {error}"))
        })?;
        let mut out = std::fs::File::create(&tmp)
            .map_err(|error| AppError::Sidecar(format!("cannot write rclone binary: {error}")))?;
        std::io::copy(&mut file, &mut out)
            .map_err(|error| AppError::Sidecar(format!("cannot extract rclone binary: {error}")))?;
        Ok(())
    })();
    if let Err(error) = extract_result {
        let _ = std::fs::remove_file(&tmp);
        return Err(error);
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    }

    if let Err(error) = commit_temp_file(&target, &tmp, Some(&backup)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(error);
    }

    Ok(target)
}

/// Replace `target` with `tmp`, optionally keeping the previous `target` at
/// `backup`. On failure, restore an already-moved target where possible.
fn commit_temp_file(target: &Path, tmp: &Path, backup: Option<&Path>) -> Result<(), AppError> {
    let had_target = target.is_file();
    let mut backed_up = false;

    if had_target {
        if let Some(backup) = backup {
            if backup.exists() {
                std::fs::remove_file(backup).map_err(|error| {
                    AppError::Sidecar(format!("cannot remove old rclone backup: {error}"))
                })?;
            }
            std::fs::rename(target, backup).map_err(|error| {
                AppError::Sidecar(format!("cannot back up current rclone: {error}"))
            })?;
            backed_up = true;
        } else {
            std::fs::remove_file(target).map_err(|error| {
                AppError::Sidecar(format!("cannot replace current rclone: {error}"))
            })?;
        }
    }

    match std::fs::rename(tmp, target) {
        Ok(()) => Ok(()),
        Err(error) => {
            if backed_up {
                if let Some(backup) = backup {
                    if backup.exists() && !target.exists() {
                        let _ = std::fs::rename(backup, target);
                    }
                }
            }
            Err(AppError::Sidecar(format!(
                "cannot install updated rclone: {error}"
            )))
        }
    }
}

/// Windows console-subsystem children allocate a visible console window
/// even when their stdio is nulled. `CREATE_NO_WINDOW` suppresses it so
/// the sidecar runs detached in the background.
#[cfg(windows)]
pub(crate) fn prevent_console_window(command: &mut Command) {
    const CREATE_NO_WINDOW: u32 = 0x00000008;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub(crate) fn prevent_console_window(_command: &mut Command) {}

impl RcloneSidecar {
    /// Spawns the sidecar, reporting first-run download progress (e.g.
    /// "downloading rclone v1.75.2") through the given callback. The launcher
    /// runs on the blocking thread pool, so the callback must be `Send + Sync`
    /// (the supervisor forwards these messages as `sidecar:status` events).
    pub fn spawn_with(progress: SpawnProgress<'_>) -> Result<Self, AppError> {
        Self::spawn_with_source(progress, RcloneSource::Bundled, "", None)
    }

    /// Spawn rclone from the user-selected source. `app_data_dir` hosts
    /// verified Bundled updates and receives read-only-install first-run
    /// downloads; it does not change rclone's config location.
    pub fn spawn_with_source(
        progress: SpawnProgress<'_>,
        source: RcloneSource,
        custom_path: &str,
        app_data_dir: Option<PathBuf>,
    ) -> Result<Self, AppError> {
        if source == RcloneSource::Bundled
            && resolve_bundled_binary(app_data_dir.as_deref()).is_none()
        {
            // First-run: download official rclone before continuing. Prefer
            // app data when no shipped sidecar exists; it need not be writable
            // next to a system-installed read-only app.
            progress("downloading rclone (first run)");
            if let Some(app_data_dir) = app_data_dir.as_deref() {
                download_latest_rclone_to_shadow(app_data_dir, progress, None)?;
            } else {
                download_rclone_binary(progress)?;
            }
        }

        let path =
            resolve_binary(source, custom_path, app_data_dir.as_deref()).ok_or_else(|| {
                match source {
                    RcloneSource::Bundled => {
                        AppError::Sidecar("bundled rclone binary not found".to_string())
                    }
                    RcloneSource::System => AppError::Sidecar(
                        "no rclone binary found on PATH; install rclone or choose another rclone source"
                            .to_string(),
                    ),
                    RcloneSource::Custom => AppError::Sidecar(
                        "custom rclone binary not found; check the configured path".to_string(),
                    ),
                }
            })?;

        let port = free_port()?;
        let user = "app".to_string();
        let pass = Uuid::new_v4().to_string();
        let mut command = Command::new(path);
        command
            .arg("rcd")
            .arg(format!("--rc-addr=127.0.0.1:{port}"))
            .arg(format!("--rc-user={user}"))
            .arg(format!("--rc-pass={pass}"));
        Self::spawn_command(command, port, user, pass)
    }

    pub(super) fn spawn_command(
        mut command: Command,
        port: u16,
        user: String,
        pass: String,
    ) -> Result<Self, AppError> {
        prevent_console_window(&mut command);
        let child = command
            .kill_on_drop(true)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|_| AppError::Sidecar("cannot start rclone".to_string()))?;
        Ok(Self {
            port,
            user,
            pass,
            child,
        })
    }

    pub async fn wait_until_ready(
        &self,
        deadline: Duration,
    ) -> Result<serde_json::Value, AppError> {
        let api = RcloneApi::new(self.port, &self.user, &self.pass);
        tokio::time::timeout(deadline, async {
            loop {
                if let Ok(Ok(version)) =
                    tokio::time::timeout(Duration::from_secs(1), api.version()).await
                {
                    return version;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        })
        .await
        .map_err(|_| AppError::Sidecar("rclone readiness timed out".to_string()))
    }

    pub async fn stop(&mut self) -> Result<(), AppError> {
        crate::rclone::process::stop_child(&mut self.child).await
    }

    pub fn is_running(&mut self) -> bool {
        self.child
            .try_wait()
            .map(|status| status.is_none())
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_binary_name_windows() {
        #[cfg(windows)]
        assert_eq!(binary_name(), "rclone.exe");
        #[cfg(not(windows))]
        assert_eq!(binary_name(), "rclone");
    }

    #[test]
    fn test_target_triple_windows() {
        #[cfg(target_os = "windows")]
        assert_eq!(target_triple(), "x86_64-pc-windows-msvc");
        #[cfg(not(target_os = "windows"))]
        assert_eq!(target_triple(), "x86_64-unknown-linux-gnu");
    }

    #[test]
    fn test_free_port_returns_valid_port() {
        let port = free_port().unwrap();
        assert!(port > 0);
    }

    #[test]
    fn test_binary_exists_returns_bool() {
        // Just verify it doesn't panic and returns a bool
        let _ = binary_exists();
    }

    #[test]
    fn parse_version_tag_extracts_tag() {
        let body = "rclone v1.75.2\n";
        assert_eq!(parse_version_tag(body), Some("v1.75.2".to_string()));
    }

    #[test]
    fn parse_version_tag_returns_none_for_garbage() {
        assert_eq!(parse_version_tag("no version here"), None);
    }

    #[test]
    fn download_asset_names_match_platform() {
        let (asset, inner) = download_asset("v1.75.2");
        #[cfg(windows)]
        {
            assert!(asset.starts_with("rclone-v1.75.2-windows-"));
            assert!(asset.ends_with(".zip"));
            assert!(inner.ends_with("/rclone.exe"));
        }
        #[cfg(target_os = "macos")]
        {
            assert!(asset.starts_with("rclone-v1.75.2-osx-"));
            assert!(inner.ends_with("/rclone"));
        }
        #[cfg(all(not(windows), not(target_os = "macos")))]
        {
            assert!(asset.starts_with("rclone-v1.75.2-linux-"));
            assert!(inner.ends_with("/rclone"));
        }
    }

    #[test]
    fn version_gt_compares_stable_numeric_versions() {
        assert!(version_gt("v1.76.0", "v1.75.2"));
        assert!(version_gt("1.75.3", "v1.75.2"));
        assert!(version_gt("v1.75.10", "v1.75.9"));
        assert!(!version_gt("v1.75.2", "v1.75.2"));
        assert!(!version_gt("v1.75.1", "v1.75.2"));
        assert!(version_gt("v1.76.0", "v1.76.0-beta.10881")); // stable > pre-release
        assert!(!version_gt("v1.76.0-beta.10881", "v1.76.0")); // not a stable upgrade backwards
        assert!(!version_gt("v1.76.0-beta.10881", "v1.76.0-beta.10880")); // beta ordering not claimed
        assert!(!version_gt("garbage", "v1.75.2"));
        assert!(!version_gt("v1.76.0", "garbage"));
    }

    #[test]
    fn bundled_resolution_prefers_app_data_shadow() {
        let dir = std::env::temp_dir().join(format!("rclone_resolve_{}", uuid::Uuid::new_v4()));
        let shadow = shadow_binary_path(&dir);
        std::fs::create_dir_all(shadow.parent().unwrap()).unwrap();
        std::fs::write(&shadow, b"test").unwrap();

        assert_eq!(resolve_bundled_binary(Some(&dir)), Some(shadow.clone()));
        assert_eq!(
            resolve_binary(RcloneSource::Bundled, "", Some(&dir)),
            Some(shadow)
        );

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn custom_resolution_requires_existing_file() {
        let dir = std::env::temp_dir().join(format!("rclone_custom_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let custom = dir.join(binary_name());
        assert_eq!(
            resolve_binary(RcloneSource::Custom, custom.to_str().unwrap(), None),
            None
        );
        std::fs::write(&custom, b"test").unwrap();
        assert_eq!(
            resolve_binary(RcloneSource::Custom, custom.to_str().unwrap(), None),
            Some(custom)
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn shadow_paths_are_inside_app_data_update_dir() {
        let app_data = PathBuf::from("app-data");
        assert_eq!(
            shadow_binary_path(&app_data),
            app_data.join(BUNDLED_UPDATE_DIR).join(binary_name())
        );
        assert!(shadow_binary_backup_path(&app_data)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .ends_with(".old"));
    }

    #[test]
    fn commit_temp_file_replaces_and_keeps_backup() {
        let dir = std::env::temp_dir().join(format!("rclone_commit_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join(binary_name());
        let tmp = dir.join(".tmp-rclone");
        let backup = dir.join(format!("{}.old", binary_name()));
        std::fs::write(&target, b"old").unwrap();
        std::fs::write(&tmp, b"new").unwrap();

        commit_temp_file(&target, &tmp, Some(&backup)).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert_eq!(std::fs::read(&backup).unwrap(), b"old");
        assert!(!tmp.exists());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn target_binary_name_is_triple_suffixed() {
        let name = target_binary_name();
        assert!(name.starts_with("rclone-"));
        #[cfg(windows)]
        assert!(name.ends_with(".exe"));
    }

    #[test]
    fn find_checksum_extracts_hash_for_asset() {
        let sums =
            "abc111  rclone-v1.75.2-windows-amd64.zip\ndef222  rclone-v1.75.2-linux-amd64.zip\n";
        assert_eq!(
            find_checksum(sums, "rclone-v1.75.2-linux-amd64.zip"),
            Some("def222")
        );
        assert_eq!(find_checksum(sums, "missing.zip"), None);
    }

    #[test]
    fn sha256_hex_matches_known_vectors() {
        assert_eq!(
            sha256_hex(&[]),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"rclone"),
            "d20d4b5e7f2ab15d675ecaa9df391bc6d8a43d352ffb9fd0916c1a3e5fce8361"
        );
    }

    #[test]
    fn download_client_builds() {
        assert!(download_client().is_ok());
    }
}
