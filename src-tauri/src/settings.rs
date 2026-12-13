use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use tauri::Manager;

use crate::error::AppError;
use crate::storage;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default)]
    pub bandwidth_limit: String,
    #[serde(default = "default_log_level")]
    pub log_level: String,
    #[serde(default)]
    pub autostart: bool,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default = "default_true")]
    pub notify_on_success: bool,
    #[serde(default = "default_true")]
    pub notify_on_failure: bool,
    #[serde(default)]
    pub catch_up_missed_runs: bool,
    /// Which rclone binary powers the sidecar. Defaults to app-bundled.
    #[serde(default)]
    pub rclone_source: RcloneSource,
    /// Full path to a user-selected rclone binary; used when
    /// `rclone_source == RcloneSource::Custom`.
    #[serde(default)]
    pub rclone_path: String,
}

/// Which rclone binary the app runs. Older settings files receive
/// [`RcloneSource::Bundled`]; every variant falls back to a clear launch
/// error, never a silent switch to another binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum RcloneSource {
    /// App-shipped sidecar, or a verified user-updated app-data copy.
    #[default]
    Bundled,
    /// An rclone binary already installed on this device (found on `PATH`).
    System,
    /// A user-chosen rclone binary path.
    Custom,
}

fn default_log_level() -> String {
    "info".to_string()
}

fn default_true() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            bandwidth_limit: String::new(),
            log_level: default_log_level(),
            autostart: false,
            close_to_tray: true,
            notify_on_success: true,
            notify_on_failure: true,
            catch_up_missed_runs: false,
            rclone_source: RcloneSource::Bundled,
            rclone_path: String::new(),
        }
    }
}

fn validate(settings: &AppSettings) -> Result<(), AppError> {
    if settings.bandwidth_limit.len() > 32 {
        return Err(AppError::Other(
            "bandwidth limit must be 32 characters or fewer".to_string(),
        ));
    }
    if settings.bandwidth_limit.chars().any(char::is_whitespace) {
        return Err(AppError::Other(
            "bandwidth limit cannot contain spaces".to_string(),
        ));
    }
    if !matches!(
        settings.log_level.to_ascii_lowercase().as_str(),
        "error" | "notice" | "info" | "debug"
    ) {
        return Err(AppError::Other(
            "log level must be one of error, notice, info, debug".to_string(),
        ));
    }
    if settings.rclone_path.len() > 4096 {
        return Err(AppError::Other(
            "rclone path must be 4096 characters or fewer".to_string(),
        ));
    }
    if settings.rclone_source == RcloneSource::Custom && settings.rclone_path.trim().is_empty() {
        return Err(AppError::Other(
            "custom rclone source requires a binary path".to_string(),
        ));
    }
    Ok(())
}

pub struct SettingsStore {
    path: PathBuf,
    settings: RwLock<AppSettings>,
}

impl SettingsStore {
    pub fn new_with_path(path: PathBuf) -> Self {
        let (settings, warning) = storage::load_json_or_quarantine::<AppSettings>(&path);
        if let Some(warning) = warning {
            eprintln!("settings store: {warning}");
        }
        SettingsStore {
            path,
            settings: RwLock::new(settings.unwrap_or_default()),
        }
    }

    pub fn load(app: &tauri::AppHandle) -> Result<Self, AppError> {
        let dir = app.path().app_data_dir()?;
        Ok(Self::new_with_path(dir.join("settings.json")))
    }

    pub fn get(&self) -> AppSettings {
        self.settings
            .read()
            .map(|settings| settings.clone())
            .unwrap_or_default()
    }

    pub async fn set(&self, settings: AppSettings) -> Result<(), AppError> {
        validate(&settings)?;
        storage::atomic_write_json(&self.path, &settings)
            .await
            .map_err(|error| AppError::Other(error.to_string()))?;
        if let Ok(mut current) = self.settings.write() {
            *current = settings;
        }
        Ok(())
    }
}

pub type SharedSettingsStore = Arc<SettingsStore>;

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn old_files_receive_defaults() {
        let dir = std::env::temp_dir().join(format!("settings_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, r#"{"bandwidthLimit":"5M"}"#).unwrap();

        let store = SettingsStore::new_with_path(path);
        let settings = store.get();
        assert_eq!(settings.bandwidth_limit, "5M");
        assert_eq!(settings.log_level, "info");
        assert!(settings.close_to_tray);
        assert!(settings.notify_on_success);
        assert!(!settings.catch_up_missed_runs);
        assert_eq!(settings.rclone_source, RcloneSource::Bundled);
        assert!(settings.rclone_path.is_empty());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rclone_source_serialization_and_validation() {
        let mut value = AppSettings::default();
        assert_eq!(
            serde_json::to_value(&value).unwrap()["rcloneSource"],
            "bundled"
        );
        value.rclone_source = RcloneSource::System;
        assert_eq!(
            serde_json::to_value(&value).unwrap()["rcloneSource"],
            "system"
        );
        value.rclone_source = RcloneSource::Custom;
        assert!(validate(&value).is_err());
        value.rclone_path = "/usr/bin/rclone".to_string();
        assert!(validate(&value).is_ok());
        value.rclone_path = "   ".to_string();
        assert!(validate(&value).is_err());
    }

    #[tokio::test]
    async fn validates_and_persists() {
        let dir = std::env::temp_dir().join(format!("settings_{}", uuid::Uuid::new_v4()));
        let path = dir.join("settings.json");
        let store = SettingsStore::new_with_path(path.clone());

        let mut settings = store.get();
        settings.bandwidth_limit = "10M".to_string();
        settings.notify_on_failure = false;
        store.set(settings.clone()).await.unwrap();
        assert_eq!(store.get(), settings);

        let reloaded = SettingsStore::new_with_path(path);
        assert_eq!(reloaded.get(), settings);

        let mut invalid = store.get();
        invalid.log_level = "verbose".to_string();
        assert!(store.set(invalid).await.is_err());

        let _ = std::fs::remove_dir_all(dir);
    }
}
