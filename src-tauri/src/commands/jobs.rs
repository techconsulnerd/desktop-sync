use chrono::NaiveTime;
use tauri::State;

use crate::error::AppError;
use crate::jobs::run_store::SharedJobRunStore;
use crate::jobs::runner::SharedJobRunner;
use crate::jobs::scheduler::SharedScheduler;
use crate::jobs::store::SharedJobStore;
use crate::model::job::{FolderEntry, JobRun, RunTrigger, Schedule, ScheduleSnapshot, SyncJob};
use crate::rclone::supervisor::Supervisor;

#[tauri::command]
pub async fn list_jobs(store: State<'_, SharedJobStore>) -> Result<Vec<SyncJob>, AppError> {
    Ok(store.list().await)
}

fn validate_job(job: &SyncJob) -> Result<(), AppError> {
    if job.name.trim().is_empty() {
        return Err(AppError::Job("job name cannot be empty".to_string()));
    }
    if job.source.trim().is_empty() {
        return Err(AppError::Job("job source cannot be empty".to_string()));
    }
    if job.destination.trim().is_empty() {
        return Err(AppError::Job("job destination cannot be empty".to_string()));
    }
    if job.source.trim() == job.destination.trim() {
        return Err(AppError::Job(
            "source and destination must be different".to_string(),
        ));
    }
    match &job.schedule {
        Schedule::Interval { interval_seconds } if *interval_seconds < 60 => {
            return Err(AppError::Job(
                "interval schedules must be at least 60 seconds".to_string(),
            ));
        }
        Schedule::Daily { time } if NaiveTime::parse_from_str(time, "%H:%M").is_err() => {
            return Err(AppError::Job(
                "daily schedule time must be HH:MM".to_string(),
            ));
        }
        _ => {}
    }
    if job.options.bandwidth.len() > 32 || job.options.bandwidth.chars().any(char::is_whitespace) {
        return Err(AppError::Job(
            "bandwidth limit must be at most 32 characters without spaces".to_string(),
        ));
    }
    if job.options.excludes.len() > 100 {
        return Err(AppError::Job(
            "a job can have at most 100 exclude patterns".to_string(),
        ));
    }
    Ok(())
}

#[tauri::command]
pub async fn upsert_job(
    store: State<'_, SharedJobStore>,
    mut job: SyncJob,
) -> Result<(), AppError> {
    if job.id.trim().is_empty() {
        job.id = uuid::Uuid::new_v4().to_string();
    }
    validate_job(&job)?;
    store.upsert(job).await
}

#[tauri::command]
pub async fn delete_job(
    store: State<'_, SharedJobStore>,
    runner: State<'_, SharedJobRunner>,
    job_id: String,
) -> Result<(), AppError> {
    if runner.is_job_active(&job_id).await {
        return Err(AppError::Job(
            "cancel the active run before deleting this job".to_string(),
        ));
    }
    store.delete(&job_id).await
}

#[tauri::command]
pub async fn run_job(
    store: State<'_, SharedJobStore>,
    runner: State<'_, SharedJobRunner>,
    job_id: String,
) -> Result<JobRun, AppError> {
    let jobs = store.list().await;
    let job = jobs
        .into_iter()
        .find(|job| job.id == job_id)
        .ok_or_else(|| AppError::Job(format!("job '{}' not found", job_id)))?;

    runner.run(&job, RunTrigger::Manual).await
}

#[tauri::command]
pub async fn cancel_job(
    runner: State<'_, SharedJobRunner>,
    run_id: String,
) -> Result<(), AppError> {
    runner.cancel(&run_id).await
}

#[tauri::command]
pub async fn list_runs(
    run_store: State<'_, SharedJobRunStore>,
    job_id: Option<String>,
) -> Result<Vec<JobRun>, AppError> {
    if let Some(id) = job_id {
        Ok(run_store.list_for_job(&id).await)
    } else {
        Ok(run_store.list_recent(200).await)
    }
}

#[tauri::command]
pub async fn clear_runs(run_store: State<'_, SharedJobRunStore>) -> Result<(), AppError> {
    run_store.clear().await
}

#[tauri::command]
pub async fn list_schedule(
    scheduler: State<'_, SharedScheduler>,
) -> Result<ScheduleSnapshot, AppError> {
    scheduler.snapshot().await
}

#[tauri::command]
pub async fn browse_folder(
    sidecar: State<'_, Supervisor>,
    fs: String,
    path: String,
) -> Result<Vec<FolderEntry>, AppError> {
    let api = sidecar.ensure_api().await?;
    let response = api.list_dir(&fs, &path).await?;
    let mut entries = Vec::new();

    if let Some(list) = response.get("list").and_then(|value| value.as_array()) {
        for item in list {
            let name = item
                .get("Name")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            let path = item
                .get("Path")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            let is_dir = item
                .get("IsDir")
                .and_then(|value| value.as_bool())
                .unwrap_or(false);
            if !name.is_empty() {
                entries.push(FolderEntry { name, path, is_dir });
            }
        }
    }

    entries.sort_by(|a, b| {
        if a.is_dir == b.is_dir {
            a.name.cmp(&b.name)
        } else if a.is_dir {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        }
    });

    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::job::{JobOptions, SyncDirection};

    fn job() -> SyncJob {
        SyncJob {
            id: "job-1".to_string(),
            name: "Documents".to_string(),
            direction: SyncDirection::Sync,
            source: "localdisk:/docs".to_string(),
            destination: "gdrive:/docs".to_string(),
            schedule: Schedule::Manual,
            options: JobOptions {
                dry_run: false,
                allow_deletes: false,
                bandwidth: String::new(),
                excludes: Vec::new(),
            },
            enabled: true,
        }
    }

    #[test]
    fn accepts_a_valid_job() {
        assert!(validate_job(&job()).is_ok());
    }

    #[test]
    fn rejects_empty_names_and_paths() {
        let mut invalid = job();
        invalid.name = "  ".to_string();
        assert!(validate_job(&invalid).is_err());

        let mut invalid = job();
        invalid.source = String::new();
        assert!(validate_job(&invalid).is_err());

        let mut invalid = job();
        invalid.destination = String::new();
        assert!(validate_job(&invalid).is_err());
    }

    #[test]
    fn rejects_identical_paths() {
        let mut invalid = job();
        invalid.destination = invalid.source.clone();
        assert!(validate_job(&invalid).is_err());
    }

    #[test]
    fn validates_schedules() {
        let mut invalid = job();
        invalid.schedule = Schedule::Interval {
            interval_seconds: 30,
        };
        assert!(validate_job(&invalid).is_err());

        let mut valid = job();
        valid.schedule = Schedule::Interval {
            interval_seconds: 60,
        };
        assert!(validate_job(&valid).is_ok());

        let mut invalid = job();
        invalid.schedule = Schedule::Daily {
            time: "25:00".to_string(),
        };
        assert!(validate_job(&invalid).is_err());

        let mut valid = job();
        valid.schedule = Schedule::Daily {
            time: "02:30".to_string(),
        };
        assert!(validate_job(&valid).is_ok());
    }

    #[test]
    fn validates_options() {
        let mut invalid = job();
        invalid.options.bandwidth = "10 M".to_string();
        assert!(validate_job(&invalid).is_err());

        let mut invalid = job();
        invalid.options.excludes = (0..101).map(|index| format!("*.{index}")).collect();
        assert!(validate_job(&invalid).is_err());
    }
}
