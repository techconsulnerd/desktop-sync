use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncDirection {
    Sync,
    Copy,
    Move,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "type"
)]
pub enum Schedule {
    Manual,
    Interval {
        #[serde(alias = "interval_seconds")]
        interval_seconds: u64,
    },
    Daily {
        time: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobOptions {
    pub dry_run: bool,
    pub allow_deletes: bool,
    pub bandwidth: String,
    pub excludes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncJob {
    pub id: String,
    pub name: String,
    pub direction: SyncDirection,
    pub source: String,
    pub destination: String,
    pub schedule: Schedule,
    pub options: JobOptions,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum JobRunStatus {
    Running,
    Success,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum RunTrigger {
    #[default]
    Manual,
    Scheduled,
}

/// One captured error from a sync run. `path` is set when the error is tied
/// to a specific file and `at` is an RFC3339 timestamp of when it was seen.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RunError {
    pub message: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobRun {
    pub run_id: String,
    pub job_id: String,
    #[serde(default)]
    pub job_name: String,
    #[serde(default)]
    pub trigger: RunTrigger,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub status: JobRunStatus,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub bytes_transferred: u64,
    #[serde(default)]
    pub files_transferred: u64,
    /// Chronological list of captured errors. Optional for backwards
    /// compatibility with runs persisted by an older version.
    #[serde(default)]
    pub errors: Vec<RunError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferStats {
    pub bytes_total: u64,
    pub bytes_transferred: u64,
    pub speed: f64,
    pub eta_seconds: Option<u64>,
    pub current_file: Option<String>,
    #[serde(default)]
    pub files_transferred: u64,
    #[serde(default)]
    pub errors: u64,
    #[serde(default)]
    pub last_error: Option<String>,
    /// Newest errors captured during this run (bounded preview of the full
    /// list persisted on the `JobRun`).
    #[serde(default)]
    pub recent_errors: Vec<RunError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobUpdateEvent {
    pub run_id: String,
    pub job_id: String,
    pub status: JobRunStatus,
    pub stats: Option<TransferStats>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobFinishedEvent {
    pub run_id: String,
    pub job_id: String,
    pub status: JobRunStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleInfo {
    pub job_id: String,
    pub next_run_at: Option<String>,
    pub last_run_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleSnapshot {
    pub paused: bool,
    pub jobs: Vec<ScheduleInfo>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_schedule_uses_camel_case_fields() {
        let schedule = Schedule::Interval {
            interval_seconds: 3600,
        };
        let value = serde_json::to_value(&schedule).unwrap();
        assert_eq!(value["type"], "interval");
        assert_eq!(value["intervalSeconds"], 3600);

        let parsed: Schedule = serde_json::from_value(value).unwrap();
        assert!(matches!(
            parsed,
            Schedule::Interval {
                interval_seconds: 3600
            }
        ));
    }

    #[test]
    fn interval_schedule_accepts_legacy_snake_case() {
        let value = serde_json::json!({
            "type": "interval",
            "interval_seconds": 60
        });
        let parsed: Schedule = serde_json::from_value(value).unwrap();
        assert!(matches!(
            parsed,
            Schedule::Interval {
                interval_seconds: 60
            }
        ));
    }

    #[test]
    fn run_defaults_are_backwards_compatible() {
        let run: JobRun = serde_json::from_value(serde_json::json!({
            "runId": "r1",
            "jobId": "j1",
            "startedAt": "2026-10-30T00:00:00Z",
            "status": "success"
        }))
        .unwrap();
        assert_eq!(run.trigger, RunTrigger::Manual);
        assert_eq!(run.job_name, "");
        assert_eq!(run.bytes_transferred, 0);
        assert!(run.error.is_none());
        // Runs persisted before error capture existed load with an empty list.
        assert!(run.errors.is_empty());
    }

    #[test]
    fn run_errors_round_trip_camel_case() {
        let error = RunError {
            message: "corrupted on transfer".to_string(),
            path: Some("docs/file.txt".to_string()),
            at: "2026-11-03T10:00:00Z".to_string(),
        };
        let value = serde_json::to_value(&error).unwrap();
        assert_eq!(value["message"], "corrupted on transfer");
        assert_eq!(value["path"], "docs/file.txt");
        assert_eq!(value["at"], "2026-11-03T10:00:00Z");
    }
}
