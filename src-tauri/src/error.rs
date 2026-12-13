use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Clone, Error, Serialize)]
#[serde(tag = "kind", content = "message")]
pub enum AppError {
    #[error("io error: {0}")]
    Io(String),
    #[error("rclone error: {0}")]
    Rclone(String),
    #[error("sidecar error: {0}")]
    Sidecar(String),
    #[error("job error: {0}")]
    Job(String),
    #[error("{0}")]
    Other(String),
}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        AppError::Io(err.to_string())
    }
}

impl From<reqwest::Error> for AppError {
    fn from(err: reqwest::Error) -> Self {
        let category = if err.is_timeout() {
            "request timed out"
        } else if err.is_connect() {
            "connection failed"
        } else {
            "transport failed"
        };
        AppError::Rclone(category.to_string())
    }
}

impl From<tauri::Error> for AppError {
    fn from(err: tauri::Error) -> Self {
        AppError::Other(err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_error_does_not_expose_its_url() {
        let error = reqwest::Client::new()
            .get("http://dummy-user:dummy-secret@example.invalid:invalid")
            .build()
            .unwrap_err();
        let error = AppError::from(error);
        let diagnostic = format!(
            "{error} {error:?} {}",
            serde_json::to_string(&error).unwrap()
        );
        assert!(!diagnostic.contains("dummy-secret"));
        assert!(!diagnostic.contains("example.invalid"));
    }
}
