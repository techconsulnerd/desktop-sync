//! Opens rclone's local OAuth consent URL in the user's browser.
//!
//! The bundled rclone normally opens the browser itself, but inside a Linux
//! AppImage the child inherits `LD_LIBRARY_PATH`, `XDG_DATA_DIRS` and friends
//! pointing into the read-only mount. The host opener (`xdg-open` -> `gio` /
//! `kde-open`) then loads the AppImage's Debian-built libraries and exits
//! without opening anything. On Linux we therefore run the host opener with
//! those variables filtered, and every platform always gets the URL surfaced
//! in the UI as a fallback.

use std::process::{Command, Stdio};

use crate::error::AppError;

/// Environment keys that contain a list of paths. Entries under `$APPDIR` are
/// dropped before the host opener runs.
#[cfg(target_os = "linux")]
const PATH_LISTS: &[&str] = &[
    "PATH",
    "LD_LIBRARY_PATH",
    "XDG_DATA_DIRS",
    "XDG_CONFIG_DIRS",
    "GIO_EXTRA_MODULES",
    "GI_TYPELIB_PATH",
    "GTK_PATH",
    "QT_PLUGIN_PATH",
    "PYTHONPATH",
    "PERLLIB",
    "GST_PLUGIN_SYSTEM_PATH",
    "GST_PLUGIN_SYSTEM_PATH_1_0",
];

/// Environment keys that hold a single path. They are removed when the value
/// points inside the AppImage mount.
#[cfg(target_os = "linux")]
const SINGLE_PATHS: &[&str] = &[
    "GIO_MODULE_DIR",
    "GSETTINGS_SCHEMA_DIR",
    "GTK_DATA_PREFIX",
    "GTK_EXE_PREFIX",
    "GTK_IM_MODULE_FILE",
    "GDK_PIXBUF_MODULE_FILE",
    "GDK_PIXBUF_MODULEDIR",
    "QT_QPA_PLATFORM_PLUGIN_PATH",
    "PYTHONHOME",
];

/// Variables that only describe the AppImage process and must not leak into a
/// host program.
#[cfg(target_os = "linux")]
const APPIMAGE_ONLY: &[&str] = &["APPDIR", "APPIMAGE"];

fn invalid_url() -> AppError {
    AppError::Other("not an rclone authorization link".to_string())
}

/// Accepts the loopback consent URL printed by `rclone authorize`, with or
/// without its `http://` scheme. Anything else is rejected so a compromised
/// process cannot make the app open an arbitrary URL.
pub fn validate_auth_url(url: &str) -> Result<String, AppError> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(invalid_url());
    }
    let normalized = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    // Keep only characters that occur in rclone's consent URL. Besides
    // rejecting non-loopback hosts below, this prevents shell metacharacters
    // from reaching the Windows `cmd /C start` opener.
    if !normalized.bytes().all(|byte| {
        byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'.' | b'_' | b'~' | b':' | b'/' | b'?' | b'=' | b'+' | b'[' | b']'
            )
    }) {
        return Err(invalid_url());
    }
    let rest = normalized
        .strip_prefix("http://")
        .or_else(|| normalized.strip_prefix("https://"))
        .ok_or_else(invalid_url)?;
    let authority = rest.split('/').next().unwrap_or_default();
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    if !matches!(host, "127.0.0.1" | "localhost" | "::1") {
        return Err(invalid_url());
    }
    if !rest.contains("/auth") {
        return Err(invalid_url());
    }
    Ok(normalized)
}

/// Opens a validated rclone authorization URL in the default browser.
pub fn open_url(url: &str) -> Result<(), AppError> {
    let url = validate_auth_url(url)?;
    open_platform(&url)
}

#[cfg(target_os = "linux")]
fn open_platform(url: &str) -> Result<(), AppError> {
    let appdir = std::env::var_os("APPDIR").map(std::path::PathBuf::from);
    let adjustments = appdir
        .as_deref()
        .map(sanitize_environment)
        .unwrap_or_default();
    let home = std::env::var_os("HOME");
    let mut last_error = String::from("no browser opener is available");

    for candidate in linux_candidates(url) {
        let mut command = Command::new(&candidate.program);
        command
            .args(&candidate.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(home) = &home {
            command.current_dir(home);
        }
        apply_environment(&mut command, &adjustments);
        match command.status() {
            Ok(status) if status.success() => return Ok(()),
            Ok(_) => {
                last_error = format!(
                    "{} exited without opening a browser",
                    candidate.program.to_string_lossy()
                );
            }
            Err(error) => {
                last_error = format!(
                    "cannot run {}: {error}",
                    candidate.program.to_string_lossy()
                );
            }
        }
    }

    Err(AppError::Other(last_error))
}

#[cfg(target_os = "macos")]
fn open_platform(url: &str) -> Result<(), AppError> {
    run_simple("open", &[url])
}

#[cfg(target_os = "windows")]
fn open_platform(url: &str) -> Result<(), AppError> {
    use std::os::windows::process::CommandExt;

    // `start` is a cmd builtin; the empty argument is its window title so the
    // URL is not mistaken for one. CREATE_NO_WINDOW hides the console.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let status = Command::new("cmd")
        .args(["/C", "start", "", url])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| AppError::Other(format!("cannot open browser: {error}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(AppError::Other(
            "the browser opener exited with a failure status".to_string(),
        ))
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn open_platform(url: &str) -> Result<(), AppError> {
    run_simple("xdg-open", &[url])
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn run_simple(program: &str, args: &[&str]) -> Result<(), AppError> {
    let status = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| AppError::Other(format!("cannot open browser: {error}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(AppError::Other(
            "the browser opener exited with a failure status".to_string(),
        ))
    }
}

#[cfg(target_os = "linux")]
#[derive(Debug, PartialEq)]
struct OpenCandidate {
    program: std::ffi::OsString,
    args: Vec<std::ffi::OsString>,
}

#[cfg(target_os = "linux")]
fn candidate(program: &str, args: &[&str]) -> OpenCandidate {
    OpenCandidate {
        program: program.into(),
        args: args.iter().map(|arg| (*arg).into()).collect(),
    }
}

#[cfg(target_os = "linux")]
fn linux_candidates(url: &str) -> Vec<OpenCandidate> {
    // The absolute path wins over a stale xdg-open bundled inside an older
    // AppImage, and `gio open` is the GNOME handler that actually works when
    // the xdg-utils script cannot detect the desktop.
    vec![
        candidate("/usr/bin/xdg-open", &[url]),
        candidate("xdg-open", &[url]),
        candidate("/usr/bin/gio", &["open", url]),
        candidate("gio", &["open", url]),
        candidate("kde-open5", &[url]),
        candidate("kde-open", &[url]),
        candidate("gnome-open", &[url]),
    ]
}

#[cfg(target_os = "linux")]
#[derive(Debug, PartialEq)]
struct EnvAdjustment {
    key: &'static str,
    value: Option<std::ffi::OsString>,
}

#[cfg(target_os = "linux")]
fn sanitize_environment(appdir: &std::path::Path) -> Vec<EnvAdjustment> {
    let mut adjustments = Vec::new();

    for &key in APPIMAGE_ONLY {
        if std::env::var_os(key).is_some() {
            adjustments.push(EnvAdjustment { key, value: None });
        }
    }

    for &key in PATH_LISTS {
        let Some(value) = std::env::var_os(key) else {
            continue;
        };
        match filter_path_list(&value, appdir) {
            Some(filtered) => {
                if filtered != value {
                    adjustments.push(EnvAdjustment {
                        key,
                        value: Some(filtered),
                    });
                }
            }
            None => adjustments.push(EnvAdjustment { key, value: None }),
        }
    }

    if let Some(value) = std::env::var_os("LD_PRELOAD") {
        match filter_ld_preload(&value, appdir) {
            Some(filtered) => {
                if filtered != value {
                    adjustments.push(EnvAdjustment {
                        key: "LD_PRELOAD",
                        value: Some(filtered),
                    });
                }
            }
            None => adjustments.push(EnvAdjustment {
                key: "LD_PRELOAD",
                value: None,
            }),
        }
    }

    for &key in SINGLE_PATHS {
        let Some(value) = std::env::var_os(key) else {
            continue;
        };
        if path_is_inside(&value, appdir) {
            adjustments.push(EnvAdjustment { key, value: None });
        }
    }

    adjustments
}

#[cfg(target_os = "linux")]
fn filter_path_list(
    value: &std::ffi::OsStr,
    appdir: &std::path::Path,
) -> Option<std::ffi::OsString> {
    let entries: Vec<_> = std::env::split_paths(value)
        .filter(|entry| !path_is_inside(entry.as_os_str(), appdir))
        .collect();
    if entries.is_empty() {
        None
    } else {
        std::env::join_paths(entries).ok()
    }
}

#[cfg(target_os = "linux")]
fn filter_ld_preload(
    value: &std::ffi::OsStr,
    appdir: &std::path::Path,
) -> Option<std::ffi::OsString> {
    let text = value.to_string_lossy();
    let kept: Vec<_> = text
        .split(|c: char| c == ':' || c.is_whitespace())
        .filter(|entry| !entry.is_empty())
        .filter(|entry| !path_is_inside(std::ffi::OsStr::new(entry), appdir))
        .collect();
    if kept.is_empty() {
        None
    } else {
        Some(kept.join(" ").into())
    }
}

#[cfg(target_os = "linux")]
fn path_is_inside(value: &std::ffi::OsStr, appdir: &std::path::Path) -> bool {
    std::path::Path::new(value).starts_with(appdir)
}

#[cfg(target_os = "linux")]
fn apply_environment(command: &mut Command, adjustments: &[EnvAdjustment]) {
    for adjustment in adjustments {
        match &adjustment.value {
            Some(value) => {
                command.env(adjustment.key, value);
            }
            None => {
                command.env_remove(adjustment.key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_rclone_consent_urls_with_and_without_scheme() {
        assert_eq!(
            validate_auth_url("http://127.0.0.1:53682/auth?state=abc").unwrap(),
            "http://127.0.0.1:53682/auth?state=abc"
        );
        assert_eq!(
            validate_auth_url("127.0.0.1:53682/auth?state=abc").unwrap(),
            "http://127.0.0.1:53682/auth?state=abc"
        );
        assert_eq!(
            validate_auth_url("http://localhost:53682/auth?state=abc").unwrap(),
            "http://localhost:53682/auth?state=abc"
        );
        assert_eq!(
            validate_auth_url("127.0.0.1:53682/auth?state=a-b_c~d+e").unwrap(),
            "http://127.0.0.1:53682/auth?state=a-b_c~d+e"
        );
        assert!(validate_auth_url("http://[::1]:53682/auth?state=abc").is_ok());
    }

    #[test]
    fn rejects_non_loopback_or_unrelated_urls() {
        for url in [
            "",
            "https://example.com/auth?state=abc",
            "http://192.168.1.10:53682/auth?state=abc",
            "http://127.0.0.1:53682/",
            "file:///etc/passwd",
            "http://127.0.0.1:53682/auth?state=abc&calc",
            "http://127.0.0.1:53682/auth?state=abc;calc",
            "http://127.0.0.1:53682/auth?state=abc%20",
            "http://127.0.0.1:53682/auth?state=abc\"",
        ] {
            assert!(validate_auth_url(url).is_err(), "{url}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn sanitizer_drops_appimage_entries_and_keeps_host_entries() {
        use std::ffi::OsStr;
        use std::path::Path;

        let appdir = Path::new("/tmp/.mount_rclone");
        let value = std::env::join_paths([
            Path::new("/tmp/.mount_rclone/usr/lib"),
            Path::new("/usr/lib64"),
            Path::new("/tmp/.mount_rclone/usr/share"),
        ])
        .unwrap();
        let filtered = filter_path_list(&value, appdir).unwrap();
        let entries: Vec<_> = std::env::split_paths(&filtered).collect();
        assert_eq!(entries, vec![std::path::PathBuf::from("/usr/lib64")]);
        assert_eq!(
            filter_path_list(OsStr::new("/tmp/.mount_rclone/usr/lib"), appdir),
            None
        );
        assert!(path_is_inside(
            OsStr::new("/tmp/.mount_rclone/usr/lib/libgio.so"),
            appdir
        ));
        assert!(!path_is_inside(OsStr::new("/usr/lib64/libgio.so"), appdir));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn sanitizer_strips_ld_preload_and_single_paths() {
        use std::ffi::{OsStr, OsString};
        use std::path::Path;

        let appdir = Path::new("/tmp/.mount_rclone");
        assert_eq!(
            filter_ld_preload(
                OsStr::new("/tmp/.mount_rclone/usr/lib/libhook.so /usr/lib64/libother.so"),
                appdir,
            )
            .unwrap(),
            OsString::from("/usr/lib64/libother.so")
        );
        assert_eq!(
            filter_ld_preload(OsStr::new("/tmp/.mount_rclone/usr/lib/libhook.so"), appdir),
            None
        );
        assert!(path_is_inside(
            OsStr::new("/tmp/.mount_rclone/usr/share/glib-2.0/schemas"),
            appdir
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_candidates_prefer_the_host_xdg_open() {
        use std::ffi::OsString;

        let candidates = linux_candidates("http://127.0.0.1:53682/auth?state=abc");
        assert_eq!(candidates[0].program, OsString::from("/usr/bin/xdg-open"));
        assert_eq!(
            candidates[0].args,
            [OsString::from("http://127.0.0.1:53682/auth?state=abc")]
        );
        assert!(candidates.iter().any(|c| c.program == "gio"));
    }
}
