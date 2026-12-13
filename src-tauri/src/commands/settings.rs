use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;

use crate::error::AppError;
use crate::jobs::runner::SharedJobRunner;
use crate::jobs::scheduler::SharedScheduler;
use crate::rclone::authorize::AuthorizationManager;
use crate::rclone::supervisor::Supervisor;
use crate::settings::{AppSettings, RcloneSource, SharedSettingsStore};

fn apply_autostart(app: &AppHandle, enabled: bool) -> Result<(), AppError> {
    let manager = app.autolaunch();
    let current = manager
        .is_enabled()
        .map_err(|error| AppError::Other(error.to_string()))?;
    if current == enabled {
        return Ok(());
    }
    if enabled {
        manager.enable()
    } else {
        manager.disable()
    }
    .map_err(|error| AppError::Other(error.to_string()))
}

#[tauri::command]
pub async fn get_settings(store: State<'_, SharedSettingsStore>) -> Result<AppSettings, AppError> {
    Ok(store.get())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)] // Tauri injects state; command args are explicit.
pub async fn update_settings(
    app: AppHandle,
    store: State<'_, SharedSettingsStore>,
    scheduler: State<'_, SharedScheduler>,
    sidecar: State<'_, Supervisor>,
    runner: State<'_, SharedJobRunner>,
    authorizations: State<'_, AuthorizationManager>,
    value: AppSettings,
    force_restart: Option<bool>,
) -> Result<AppSettings, AppError> {
    let previous = store.get();
    let source_changed =
        previous.rclone_source != value.rclone_source || previous.rclone_path != value.rclone_path;
    let force_restart = force_restart.unwrap_or(false);

    if source_changed && !force_restart && runner.any_active().await {
        return Err(AppError::Job(
            "sync runs are active; cancel them or confirm restarting rclone".to_string(),
        ));
    }
    if source_changed && authorizations.is_active().await {
        return Err(AppError::Sidecar(
            "an authorization session is active; cancel it before changing rclone source"
                .to_string(),
        ));
    }

    // Fail fast for explicitly chosen external binaries before saving a
    // source that cannot launch. Bundled keeps its first-run/update fallback.
    if value.rclone_source == RcloneSource::Custom {
        let path = std::path::PathBuf::from(value.rclone_path.trim());
        if !path.is_file() {
            return Err(AppError::Sidecar(
                "custom rclone binary not found; check the configured path".to_string(),
            ));
        }
    }
    if value.rclone_source == RcloneSource::System
        && crate::rclone::sidecar::resolve_binary(RcloneSource::System, "", None).is_none()
    {
        return Err(AppError::Sidecar(
            "no rclone binary found on PATH; install rclone or choose another source".to_string(),
        ));
    }

    apply_autostart(&app, value.autostart)?;
    store.set(value.clone()).await?;
    scheduler.set_catch_up_missed(value.catch_up_missed_runs);

    if source_changed {
        sidecar.restart().await?;
    }

    Ok(store.get())
}

#[tauri::command]
pub async fn autostart_status(app: AppHandle) -> Result<bool, AppError> {
    app.autolaunch()
        .is_enabled()
        .map_err(|error| AppError::Other(error.to_string()))
}

#[tauri::command]
pub async fn set_autostart(
    app: AppHandle,
    store: State<'_, SharedSettingsStore>,
    enabled: bool,
) -> Result<bool, AppError> {
    apply_autostart(&app, enabled)?;
    let mut settings = store.get();
    settings.autostart = enabled;
    store.set(settings).await?;
    Ok(enabled)
}
