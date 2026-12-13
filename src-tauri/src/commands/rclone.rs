use crate::error::AppError;
use crate::rclone::supervisor::{RcloneVersion, SidecarStatus, Supervisor};

#[tauri::command]
pub async fn rclone_version(
    sidecar: tauri::State<'_, Supervisor>,
) -> Result<RcloneVersion, AppError> {
    let api = sidecar.ensure_api().await?;
    let v = api.version().await?;
    Ok(RcloneVersion {
        version: v
            .get("version")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        os: v
            .get("os")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        arch: v
            .get("arch")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        os_version: v
            .get("osVersion")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
    })
}

#[tauri::command]
pub async fn sidecar_status(
    sidecar: tauri::State<'_, Supervisor>,
) -> Result<SidecarStatus, AppError> {
    Ok(sidecar.status())
}

#[cfg(test)]
mod tests {
    use crate::rclone::supervisor::{RcloneVersion, SidecarStatus};

    #[test]
    fn test_rclone_version_serialization() {
        let version = RcloneVersion {
            version: "v1.67.0".to_string(),
            os: "linux".to_string(),
            arch: "amd64".to_string(),
            os_version: "6.8.0".to_string(),
        };
        let json = serde_json::to_value(&version).unwrap();
        assert_eq!(json["version"], "v1.67.0");
        assert_eq!(json["os"], "linux");
        assert_eq!(json["arch"], "amd64");
        assert_eq!(json["osVersion"], "6.8.0");
    }

    #[test]
    fn test_sidecar_status_serialization() {
        let status = SidecarStatus {
            running: true,
            version: Some(RcloneVersion {
                version: "v1.67.0".to_string(),
                os: "linux".to_string(),
                arch: "amd64".to_string(),
                os_version: "6.8.0".to_string(),
            }),
            last_error: None,
        };
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(json["running"], true);
        assert_eq!(json["version"]["version"], "v1.67.0");
        assert!(json["lastError"].is_null());
    }

    #[test]
    fn test_sidecar_status_with_error() {
        let status = SidecarStatus {
            running: false,
            version: None,
            last_error: Some("connection refused".to_string()),
        };
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(json["running"], false);
        assert!(json["version"].is_null());
        assert_eq!(json["lastError"], "connection refused");
    }
}
