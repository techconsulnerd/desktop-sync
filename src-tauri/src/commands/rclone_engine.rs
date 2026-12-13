use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::error::AppError;
use crate::jobs::runner::SharedJobRunner;
use crate::rclone::authorize::AuthorizationManager;
use crate::rclone::sidecar::{self, prevent_console_window};
use crate::rclone::supervisor::{RcloneVersion, SidecarStatus, Supervisor};
use crate::settings::{RcloneSource, SharedSettingsStore};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RcloneEngineStatus {
    pub source: RcloneSource,
    pub binary_path: Option<String>,
    pub binary_found: bool,
    pub installed_version: Option<String>,
    pub running_version: Option<RcloneVersion>,
    pub shadow_active: bool,
    pub shadow_path: Option<String>,
    pub shadow_backup_path: Option<String>,
    pub shadow_backup_active: bool,
    pub app_bundled_path: Option<String>,
    pub system_path: Option<String>,
    pub custom_path: String,
    pub last_error: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RcloneUpdateInfo {
    pub current_version: Option<String>,
    pub latest_version: Option<String>,
    pub update_available: bool,
    pub checked_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RcloneUpdateResult {
    pub previous_version: Option<String>,
    pub current_version: Option<String>,
    pub binary_path: Option<String>,
    pub backup_path: Option<String>,
    pub checksum_verified: bool,
    pub restarted: bool,
}

fn app_data_dir(app: &AppHandle) -> Result<PathBuf, AppError> {
    app.path().app_data_dir().map_err(AppError::from)
}

fn display_path(path: Option<PathBuf>) -> Option<String> {
    path.map(|p| p.display().to_string())
}

fn source_config(store: &SharedSettingsStore) -> (RcloneSource, String) {
    let settings = store.get();
    (settings.rclone_source, settings.rclone_path)
}

fn selected_binary(
    store: &SharedSettingsStore,
    app_data_dir: Option<&std::path::Path>,
) -> Option<PathBuf> {
    let (source, custom_path) = source_config(store);
    sidecar::resolve_binary(source, &custom_path, app_data_dir)
}

async fn probe_version(binary: PathBuf) -> Option<String> {
    let mut command = tokio::process::Command::new(binary);
    command.arg("version").kill_on_drop(true);
    command.stdin(std::process::Stdio::null());
    command.stdout(std::process::Stdio::piped());
    command.stderr(std::process::Stdio::piped());
    prevent_console_window(&mut command);

    let output = tokio::time::timeout(Duration::from_secs(10), command.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{stdout}\n{stderr}");
    sidecar::parse_version_tag(&combined)
}

async fn current_version(sidecar: &Supervisor, binary: Option<PathBuf>) -> Option<String> {
    if let Some(version) = sidecar.status().version {
        if !version.version.trim().is_empty() {
            return Some(version.version);
        }
    }
    match binary {
        Some(binary) => probe_version(binary).await,
        None => None,
    }
}

fn append_tmp_suffix(path: &std::path::Path, suffix: &str) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "rclone".to_string());
    path.with_file_name(format!("{name}.{suffix}"))
}

async fn rclone_engine_status_inner(
    app: &AppHandle,
    sidecar: &Supervisor,
    store: &SharedSettingsStore,
) -> Result<RcloneEngineStatus, AppError> {
    let app_data_dir = app_data_dir(app).ok();
    let app_data_ref = app_data_dir.as_deref();
    let (source, custom_path) = source_config(store);

    let binary_path = selected_binary(store, app_data_ref);
    let binary_found = binary_path.is_some();

    let shadow_path = app_data_dir
        .as_ref()
        .map(|dir| sidecar::shadow_binary_path(dir));
    let shadow_active = shadow_path.as_ref().is_some_and(|p| p.is_file())
        && source == RcloneSource::Bundled
        && binary_path.as_ref() == shadow_path.as_ref();
    let shadow_backup_path = app_data_dir
        .as_ref()
        .map(|dir| sidecar::shadow_binary_backup_path(dir));
    let app_bundled_path = sidecar::find_bundled_in_exe_dir();
    let system_path = sidecar::resolve_binary(RcloneSource::System, "", None);
    let installed_version = match &binary_path {
        Some(binary) => probe_version(binary.clone()).await,
        None => None,
    };
    let supervisor_status = sidecar.status();

    Ok(RcloneEngineStatus {
        source,
        binary_path: display_path(binary_path),
        binary_found,
        installed_version,
        running_version: supervisor_status.version,
        shadow_active,
        shadow_path: display_path(shadow_path),
        shadow_backup_active: shadow_backup_path.as_ref().is_some_and(|p| p.is_file()),
        shadow_backup_path: display_path(shadow_backup_path),
        app_bundled_path: display_path(app_bundled_path),
        system_path: display_path(system_path),
        custom_path,
        last_error: supervisor_status.last_error,
    })
}

#[tauri::command]
pub async fn rclone_engine_status(
    app: AppHandle,
    sidecar: State<'_, Supervisor>,
    store: State<'_, SharedSettingsStore>,
) -> Result<RcloneEngineStatus, AppError> {
    rclone_engine_status_inner(&app, sidecar.inner(), store.inner()).await
}

#[tauri::command]
pub async fn probe_rclone(
    app: AppHandle,
    sidecar: State<'_, Supervisor>,
    store: State<'_, SharedSettingsStore>,
) -> Result<RcloneEngineStatus, AppError> {
    rclone_engine_status_inner(&app, sidecar.inner(), store.inner()).await
}

#[tauri::command]
pub async fn check_rclone_update(
    sidecar: State<'_, Supervisor>,
    app: AppHandle,
    store: State<'_, SharedSettingsStore>,
) -> Result<RcloneUpdateInfo, AppError> {
    let binary = selected_binary(store.inner(), app_data_dir(&app).ok().as_deref());
    let current_version = current_version(&sidecar, binary).await;

    let latest_version = tokio::task::spawn_blocking(sidecar::fetch_latest_rclone_tag)
        .await
        .map_err(|error| AppError::Sidecar(format!("rclone update check failed: {error}")))??;

    let update_available = match current_version.as_deref() {
        Some(current) => sidecar::version_gt(&latest_version, current),
        None => false,
    };

    Ok(RcloneUpdateInfo {
        current_version,
        latest_version: Some(latest_version),
        update_available,
        checked_at: chrono::Utc::now().to_rfc3339(),
    })
}

#[tauri::command]
pub async fn update_bundled_rclone(
    app: AppHandle,
    sidecar: State<'_, Supervisor>,
    store: State<'_, SharedSettingsStore>,
    runner: State<'_, SharedJobRunner>,
    authorizations: State<'_, AuthorizationManager>,
    force: Option<bool>,
    version: Option<String>,
) -> Result<RcloneUpdateResult, AppError> {
    let (source, _) = source_config(store.inner());
    if source != RcloneSource::Bundled {
        return Err(AppError::Sidecar(
            "switch rclone source to Built-in before updating app-bundled rclone".to_string(),
        ));
    }

    if authorizations.is_active().await {
        return Err(AppError::Sidecar(
            "an authorization session is active; cancel it before updating rclone".to_string(),
        ));
    }
    if runner.any_active().await && !force.unwrap_or(false) {
        return Err(AppError::Job(
            "sync runs are active; cancel them or confirm forced restart".to_string(),
        ));
    }

    if let Some(version) = version.as_deref() {
        validate_release_tag(version)?;
    }

    let app_data_dir = app_data_dir(&app)?;
    let binary_path = sidecar::shadow_binary_path(&app_data_dir);
    let backup_path = sidecar::shadow_binary_backup_path(&app_data_dir);
    let previous_version = current_version(
        &sidecar,
        selected_binary(store.inner(), Some(&app_data_dir)),
    )
    .await;
    let progress_app = app.clone();
    let progress = Arc::new(move |message: &str| {
        let _ = progress_app.emit(
            "sidecar:status",
            SidecarStatus {
                running: false,
                version: None,
                last_error: Some(message.to_string()),
            },
        );
    });

    let download_app_data_dir = app_data_dir.clone();
    let progress_for_download = progress.clone();
    let tag = version.as_deref().map(normalize_release_tag);

    sidecar
        .restart_with(move || {
            let progress: sidecar::SpawnProgress<'_> = progress_for_download.as_ref();
            sidecar::download_latest_rclone_to_shadow(&download_app_data_dir, progress, tag)
                .map(|_| ())
        })
        .await?;

    let api = sidecar.ensure_api().await?;
    let value = api.version().await?;
    let current = value
        .get("version")
        .and_then(|v| v.as_str())
        .map(ToString::to_string);

    Ok(RcloneUpdateResult {
        previous_version,
        current_version: current,
        binary_path: Some(binary_path.display().to_string()),
        backup_path: backup_path
            .is_file()
            .then(|| backup_path.display().to_string()),
        checksum_verified: true,
        restarted: true,
    })
}

fn validate_release_tag(tag: &str) -> Result<(), AppError> {
    let normalized = normalize_release_tag(tag);
    let numeric = normalized.strip_prefix('v').unwrap_or(&normalized);
    let pieces: Vec<&str> = numeric.split('.').collect();
    let valid = pieces.len() == 3
        && pieces
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    if valid {
        Ok(())
    } else {
        Err(AppError::Sidecar(
            "rclone version must be a stable tag like v1.76.0".to_string(),
        ))
    }
}

fn normalize_release_tag(tag: &str) -> String {
    let trimmed = tag.trim();
    if trimmed.starts_with('v') {
        trimmed.to_string()
    } else {
        format!("v{trimmed}")
    }
}

#[tauri::command]
pub async fn reset_bundled_rclone(
    app: AppHandle,
    sidecar: State<'_, Supervisor>,
    store: State<'_, SharedSettingsStore>,
    runner: State<'_, SharedJobRunner>,
    authorizations: State<'_, AuthorizationManager>,
    force: Option<bool>,
) -> Result<RcloneUpdateResult, AppError> {
    restart_bundled_without_shadow(app, sidecar, store, runner, authorizations, force, "reset")
        .await
}

#[tauri::command]
pub async fn rollback_bundled_rclone(
    app: AppHandle,
    sidecar: State<'_, Supervisor>,
    store: State<'_, SharedSettingsStore>,
    runner: State<'_, SharedJobRunner>,
    authorizations: State<'_, AuthorizationManager>,
    force: Option<bool>,
) -> Result<RcloneUpdateResult, AppError> {
    let (source, _) = source_config(store.inner());
    if source != RcloneSource::Bundled {
        return Err(AppError::Sidecar(
            "switch rclone source to Built-in before rolling back app-bundled rclone".to_string(),
        ));
    }
    if authorizations.is_active().await {
        return Err(AppError::Sidecar(
            "an authorization session is active; cancel it before restarting rclone".to_string(),
        ));
    }
    if runner.any_active().await && !force.unwrap_or(false) {
        return Err(AppError::Job(
            "sync runs are active; cancel them or confirm forced restart".to_string(),
        ));
    }

    let app_data_dir = app_data_dir(&app)?;
    let target = sidecar::shadow_binary_path(&app_data_dir);
    let backup = sidecar::shadow_binary_backup_path(&app_data_dir);
    let tmp = append_tmp_suffix(&target, "rollback-tmp");
    let previous_version = current_version(
        &sidecar,
        selected_binary(store.inner(), Some(&app_data_dir)),
    )
    .await;

    let target_for_restart = target.clone();
    let backup_for_restart = backup.clone();
    let tmp_for_restart = tmp.clone();
    sidecar
        .restart_with(move || {
            if !backup_for_restart.is_file() {
                return Err(AppError::Sidecar(
                    "no previous rclone backup is available".to_string(),
                ));
            }
            let _ = std::fs::remove_file(&tmp_for_restart);
            let had_target = target_for_restart.is_file();
            if had_target {
                std::fs::rename(&target_for_restart, &tmp_for_restart).map_err(AppError::from)?;
            }
            if let Err(error) = std::fs::rename(&backup_for_restart, &target_for_restart) {
                if had_target && tmp_for_restart.exists() && !target_for_restart.exists() {
                    let _ = std::fs::rename(&tmp_for_restart, &target_for_restart);
                }
                return Err(AppError::from(error));
            }
            if had_target {
                if let Err(error) = std::fs::rename(&tmp_for_restart, &backup_for_restart) {
                    let _ = std::fs::rename(&target_for_restart, &backup_for_restart);
                    let _ = std::fs::rename(&tmp_for_restart, &target_for_restart);
                    return Err(AppError::from(error));
                }
            }
            Ok(())
        })
        .await?;

    let api = sidecar.ensure_api().await?;
    let value = api.version().await?;
    let current = value
        .get("version")
        .and_then(|v| v.as_str())
        .map(ToString::to_string);

    Ok(RcloneUpdateResult {
        previous_version,
        current_version: current,
        binary_path: Some(target.display().to_string()),
        backup_path: backup.is_file().then(|| backup.display().to_string()),
        checksum_verified: false, // rollback restores backup; no new checksum check
        restarted: true,
    })
}

async fn restart_bundled_without_shadow(
    app: AppHandle,
    sidecar: State<'_, Supervisor>,
    store: State<'_, SharedSettingsStore>,
    runner: State<'_, SharedJobRunner>,
    authorizations: State<'_, AuthorizationManager>,
    force: Option<bool>,
    action: &str,
) -> Result<RcloneUpdateResult, AppError> {
    let (source, _) = source_config(store.inner());
    if source != RcloneSource::Bundled {
        return Err(AppError::Sidecar(format!(
            "switch rclone source to Built-in before {action} app-bundled rclone"
        )));
    }
    if authorizations.is_active().await {
        return Err(AppError::Sidecar(
            "an authorization session is active; cancel it before restarting rclone".to_string(),
        ));
    }
    if runner.any_active().await && !force.unwrap_or(false) {
        return Err(AppError::Job(
            "sync runs are active; cancel them or confirm forced restart".to_string(),
        ));
    }

    let app_data_dir = app_data_dir(&app)?;
    let target = sidecar::shadow_binary_path(&app_data_dir);
    let backup_path = sidecar::shadow_binary_backup_path(&app_data_dir);
    let previous_version = current_version(
        &sidecar,
        selected_binary(store.inner(), Some(&app_data_dir)),
    )
    .await;

    let target_for_restart = target.clone();
    sidecar
        .restart_with(move || {
            if target_for_restart.is_file() {
                std::fs::remove_file(&target_for_restart).map_err(AppError::from)?;
            }
            Ok(())
        })
        .await?;

    let api = sidecar.ensure_api().await?;
    let value = api.version().await?;
    let current = value
        .get("version")
        .and_then(|v| v.as_str())
        .map(ToString::to_string);

    let active = selected_binary(store.inner(), Some(&app_data_dir));
    Ok(RcloneUpdateResult {
        previous_version,
        current_version: current,
        binary_path: display_path(active),
        backup_path: backup_path
            .is_file()
            .then(|| backup_path.display().to_string()),
        checksum_verified: false,
        restarted: true,
    })
}

#[tauri::command]
pub async fn restart_rclone(
    sidecar: State<'_, Supervisor>,
    runner: State<'_, SharedJobRunner>,
    authorizations: State<'_, AuthorizationManager>,
    force: Option<bool>,
) -> Result<(), AppError> {
    if authorizations.is_active().await {
        return Err(AppError::Sidecar(
            "an authorization session is active; cancel it before restarting rclone".to_string(),
        ));
    }
    if runner.any_active().await && !force.unwrap_or(false) {
        return Err(AppError::Job(
            "sync runs are active; cancel them or confirm forced restart".to_string(),
        ));
    }
    sidecar.restart().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_tag_validation_accepts_only_stable_explicit_versions() {
        assert!(validate_release_tag("v1.76.0").is_ok());
        assert!(validate_release_tag("1.76.0").is_ok());
        assert_eq!(normalize_release_tag("1.76.0"), "v1.76.0");
        assert_eq!(normalize_release_tag("v1.76.0"), "v1.76.0");
        assert!(validate_release_tag("v1.76.0-beta").is_err());
        assert!(validate_release_tag("v1.76").is_err());
        assert!(validate_release_tag("v1.76.0/extra").is_err());
        assert!(validate_release_tag("../v1.76.0").is_err());
    }

    #[test]
    fn status_and_update_serialization_use_camel_case() {
        let status = RcloneEngineStatus {
            source: RcloneSource::Bundled,
            binary_path: Some("/app/rclone".to_string()),
            binary_found: true,
            installed_version: Some("v1.75.2".to_string()),
            running_version: None,
            shadow_active: false,
            shadow_path: None,
            shadow_backup_path: None,
            shadow_backup_active: false,
            app_bundled_path: None,
            system_path: None,
            custom_path: String::new(),
            last_error: None,
        };
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(json["source"], "bundled");
        assert_eq!(json["binaryPath"], "/app/rclone");
        assert!(json["installedVersion"].is_string());
        assert!(json.get("installed_version").is_none());

        let update = RcloneUpdateInfo {
            current_version: Some("v1.75.2".to_string()),
            latest_version: Some("v1.76.0".to_string()),
            update_available: true,
            checked_at: "2026-12-09T00:00:00Z".to_string(),
        };
        let json = serde_json::to_value(&update).unwrap();
        assert_eq!(json["currentVersion"], "v1.75.2");
        assert_eq!(json["latestVersion"], "v1.76.0");
        assert_eq!(json["updateAvailable"], true);
    }

    #[test]
    fn append_tmp_suffix_preserves_original_name() {
        let p = std::path::PathBuf::from("rclone.exe");
        assert_eq!(
            append_tmp_suffix(&p, "rollback-tmp"),
            std::path::PathBuf::from("rclone.exe.rollback-tmp")
        );
    }
}
