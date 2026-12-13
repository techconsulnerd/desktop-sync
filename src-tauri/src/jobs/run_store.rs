use std::path::PathBuf;
use std::sync::Arc;

use chrono::Utc;
use tauri::Manager;
use tokio::sync::RwLock;

use crate::error::AppError;
use crate::model::job::{JobRun, JobRunStatus};
use crate::storage;

pub struct JobRunStore {
    path: PathBuf,
    runs: RwLock<Vec<JobRun>>,
}

impl JobRunStore {
    pub fn new_with_path(path: PathBuf) -> Self {
        let (runs, warning) = storage::load_json_or_quarantine::<Vec<JobRun>>(&path);
        if let Some(warning) = warning {
            eprintln!("runs store: {warning}");
        }
        JobRunStore {
            path,
            runs: RwLock::new(runs.unwrap_or_default()),
        }
    }

    pub fn load(app: &tauri::AppHandle) -> Result<Self, AppError> {
        let dir = app.path().app_data_dir()?;
        Ok(Self::new_with_path(dir.join("runs.json")))
    }

    /// Most recent run first.
    pub async fn list_for_job(&self, job_id: &str) -> Vec<JobRun> {
        let runs = self.runs.read().await;
        runs.iter()
            .rev()
            .filter(|run| run.job_id == job_id)
            .cloned()
            .collect()
    }

    /// Most recent run first.
    pub async fn list_recent(&self, limit: usize) -> Vec<JobRun> {
        let runs = self.runs.read().await;
        runs.iter().rev().take(limit).cloned().collect()
    }

    pub async fn clear(&self) -> Result<(), AppError> {
        self.runs.write().await.clear();
        self.persist(&[]).await
    }

    /// Any run still marked `running` belongs to a previous process. Mark it
    /// failed so the UI does not show a permanently active run.
    pub async fn reconcile_interrupted(&self, message: &str) -> Result<usize, AppError> {
        let mut runs = self.runs.write().await;
        let finished_at = Utc::now().to_rfc3339();
        let mut changed = 0;
        for run in runs
            .iter_mut()
            .filter(|run| run.status == JobRunStatus::Running)
        {
            run.status = JobRunStatus::Failed;
            run.finished_at = Some(finished_at.clone());
            run.error = Some(message.to_string());
            changed += 1;
        }
        if changed > 0 {
            self.persist(&runs).await?;
        }
        Ok(changed)
    }

    pub async fn upsert(&self, run: JobRun) -> Result<(), AppError> {
        let mut runs = self.runs.write().await;
        if let Some(existing) = runs
            .iter_mut()
            .find(|existing| existing.run_id == run.run_id)
        {
            *existing = run;
        } else {
            runs.push(run);
        }
        // Keep the most recent 200 runs.
        if runs.len() > 200 {
            let drop_count = runs.len() - 200;
            runs.drain(0..drop_count);
        }
        self.persist(&runs).await
    }

    async fn persist(&self, runs: &[JobRun]) -> Result<(), AppError> {
        storage::atomic_write_json(&self.path, runs)
            .await
            .map_err(|error| AppError::Job(error.to_string()))
    }
}

pub type SharedJobRunStore = Arc<JobRunStore>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::job::RunTrigger;

    fn run(run_id: &str, job_id: &str, status: JobRunStatus) -> JobRun {
        JobRun {
            run_id: run_id.to_string(),
            job_id: job_id.to_string(),
            job_name: "Test".to_string(),
            trigger: RunTrigger::Manual,
            started_at: "2026-10-28T00:00:00Z".to_string(),
            finished_at: None,
            status,
            error: None,
            bytes_transferred: 0,
            files_transferred: 0,
            errors: Vec::new(),
        }
    }

    #[tokio::test]
    async fn lifecycle_cap_and_order() {
        let temp_dir = std::env::temp_dir().join(format!("test_runs_{}", uuid::Uuid::new_v4()));
        let store = JobRunStore::new_with_path(temp_dir.join("runs.json"));

        assert_eq!(store.list_recent(10).await.len(), 0);

        store
            .upsert(run("r1", "j1", JobRunStatus::Running))
            .await
            .unwrap();
        assert_eq!(store.list_for_job("j1").await.len(), 1);
        assert_eq!(store.list_for_job("j2").await.len(), 0);

        let mut updated = store.list_for_job("j1").await[0].clone();
        updated.status = JobRunStatus::Success;
        updated.finished_at = Some("2026-10-28T00:01:00Z".to_string());
        store.upsert(updated).await.unwrap();
        assert_eq!(
            store.list_for_job("j1").await[0].status,
            JobRunStatus::Success
        );

        for index in 2..=210 {
            store
                .upsert(run(&format!("r{index}"), "j1", JobRunStatus::Success))
                .await
                .unwrap();
        }
        let total = store.list_for_job("j1").await;
        assert_eq!(total.len(), 200);
        assert_eq!(total[0].run_id, "r210");
        assert_eq!(total[199].run_id, "r11");

        let _ = std::fs::remove_dir_all(temp_dir);
    }

    #[tokio::test]
    async fn reconciliation_fails_running_runs() {
        let temp_dir = std::env::temp_dir().join(format!("test_runs_{}", uuid::Uuid::new_v4()));
        let path = temp_dir.join("runs.json");
        let store = JobRunStore::new_with_path(path.clone());
        store
            .upsert(run("r1", "j1", JobRunStatus::Running))
            .await
            .unwrap();
        store
            .upsert(run("r2", "j1", JobRunStatus::Success))
            .await
            .unwrap();

        assert_eq!(store.reconcile_interrupted("interrupted").await.unwrap(), 1);
        let runs = store.list_for_job("j1").await;
        let interrupted = runs.iter().find(|run| run.run_id == "r1").unwrap();
        assert_eq!(interrupted.status, JobRunStatus::Failed);
        assert_eq!(interrupted.error.as_deref(), Some("interrupted"));

        let reloaded = JobRunStore::new_with_path(path);
        assert_eq!(reloaded.list_recent(10).await.len(), 2);

        let _ = std::fs::remove_dir_all(temp_dir);
    }
}
