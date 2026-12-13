use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;

/// Reads JSON from `path`. If the file exists but cannot be read or parsed, it
/// is renamed to a `.corrupt-<timestamp>.json` sibling and `(None, warning)` is
/// returned instead of silently discarding the user's data.
pub fn load_json_or_quarantine<T: DeserializeOwned>(path: &Path) -> (Option<T>, Option<String>) {
    if !path.is_file() {
        return (None, None);
    }

    let data = match std::fs::read_to_string(path) {
        Ok(data) => data,
        Err(error) => {
            return (
                None,
                Some(format!("could not read {}: {error}", path.display())),
            );
        }
    };

    match serde_json::from_str::<T>(&data) {
        Ok(value) => (Some(value), None),
        Err(error) => {
            let backup = quarantine(path);
            let backup_note = backup
                .map(|path| format!("; saved as {}", path.display()))
                .unwrap_or_default();
            (
                None,
                Some(format!(
                    "could not parse {}{backup_note}: {error}",
                    path.display()
                )),
            )
        }
    }
}

fn quarantine(path: &Path) -> Option<PathBuf> {
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ");
    let backup = path.with_extension(format!("corrupt-{stamp}.json"));
    std::fs::rename(path, &backup).ok().map(|_| backup)
}

/// Writes JSON via a temporary sibling followed by a rename. On Windows the
/// rename fails when the destination exists, so the destination is removed
/// first in that case.
pub async fn atomic_write_json<T: Serialize + ?Sized>(
    path: &Path,
    value: &T,
) -> Result<(), std::io::Error> {
    let data = serde_json::to_string_pretty(value)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    atomic_write(path, data.as_bytes()).await
}

pub async fn atomic_write(path: &Path, data: &[u8]) -> Result<(), std::io::Error> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    let temporary = path.with_extension("tmp");
    tokio::fs::write(&temporary, data).await?;

    match tokio::fs::rename(&temporary, path).await {
        Ok(()) => Ok(()),
        Err(rename_error) => {
            if !path.exists() {
                return Err(rename_error);
            }
            // Windows does not replace an existing file on rename.
            tokio::fs::remove_file(path).await?;
            tokio::fs::rename(&temporary, path).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct Record {
        value: String,
    }

    #[tokio::test]
    async fn writes_and_reads_json() {
        let dir = std::env::temp_dir().join(format!("storage_{}", uuid::Uuid::new_v4()));
        let path = dir.join("data.json");
        atomic_write_json(
            &path,
            &Record {
                value: "one".into(),
            },
        )
        .await
        .unwrap();

        let (loaded, warning) = load_json_or_quarantine::<Record>(&path);
        assert!(warning.is_none());
        assert_eq!(loaded.unwrap().value, "one");

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn quarantines_corrupt_json() {
        let dir = std::env::temp_dir().join(format!("storage_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("data.json");
        std::fs::write(&path, "not json").unwrap();

        let (loaded, warning) = load_json_or_quarantine::<Record>(&path);
        assert!(loaded.is_none());
        assert!(warning.unwrap().contains("could not parse"));
        assert!(!path.exists());
        let backups = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().contains("corrupt-"))
            .count();
        assert_eq!(backups, 1);

        let _ = std::fs::remove_dir_all(dir);
    }
}
