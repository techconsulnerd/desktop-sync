use std::path::PathBuf;
use std::sync::Arc;

use tauri::Manager;
use tokio::sync::RwLock;

use crate::error::AppError;
use crate::model::job::SyncJob;
use crate::storage;

pub struct JobStore {
    path: PathBuf,
    jobs: RwLock<Vec<SyncJob>>,
}

impl JobStore {
    pub fn new_with_path(path: PathBuf) -> Self {
        let (jobs, warning) = storage::load_json_or_quarantine::<Vec<SyncJob>>(&path);
        if let Some(warning) = warning {
            eprintln!("jobs store: {warning}");
        }
        JobStore {
            path,
            jobs: RwLock::new(jobs.unwrap_or_default()),
        }
    }

    pub fn load(app: &tauri::AppHandle) -> Result<Self, AppError> {
        let dir = app.path().app_data_dir()?;
        let path = dir.join("jobs.json");
        Ok(Self::new_with_path(path))
    }

    pub async fn list(&self) -> Vec<SyncJob> {
        self.jobs.read().await.clone()
    }

    pub async fn upsert(&self, job: SyncJob) -> Result<(), AppError> {
        let mut jobs = self.jobs.write().await;
        if let Some(existing) = jobs.iter_mut().find(|j| j.id == job.id) {
            *existing = job;
        } else {
            jobs.push(job);
        }
        self.persist(&jobs).await
    }

    pub async fn delete(&self, job_id: &str) -> Result<(), AppError> {
        let mut jobs = self.jobs.write().await;
        jobs.retain(|j| j.id != job_id);
        self.persist(&jobs).await
    }

    async fn persist(&self, jobs: &[SyncJob]) -> Result<(), AppError> {
        storage::atomic_write_json(&self.path, jobs)
            .await
            .map_err(|error| AppError::Job(error.to_string()))
    }
}

pub type SharedJobStore = Arc<JobStore>;
