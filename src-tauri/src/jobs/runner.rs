use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::Value;
use tokio::sync::RwLock;

use crate::error::AppError;
use crate::jobs::run_store::SharedJobRunStore;
use crate::model::job::{
    JobFinishedEvent, JobRun, JobRunStatus, JobUpdateEvent, RunError, RunTrigger, SyncJob,
    TransferStats,
};
use crate::rclone::api::{parse_transferred, RcloneApi, SyncRunOptions};
use crate::rclone::supervisor::Supervisor;
use crate::settings::SharedSettingsStore;

pub type StatusEmitter = Arc<dyn Fn(&str, Value) + Send + Sync>;
pub type FinishedNotifier = Arc<dyn Fn(&JobRun) + Send + Sync>;

/// How many errors are captured for a single run before the oldest entries
/// start being dropped.
const MAX_CAPTURED_ERRORS: usize = 500;
/// How many of the newest errors ship with each live `job:update` event.
const RECENT_ERRORS_PREVIEW: usize = 20;

#[derive(Clone)]
struct ActiveRun {
    run_id: String,
    job_id: String,
    job_name: String,
    trigger: RunTrigger,
    started_at: String,
    rclone_job_id: u64,
    execute_id: String,
    group: String,
    cancelled: bool,
    /// Distinct errors observed during this run, shared with the monitor task
    /// and every cancel path through the active-run map.
    errors: Arc<Mutex<ErrorCollector>>,
}

/// Captures the distinct errors of a run from two rclone sources, neither of
/// which is sufficient on its own:
///
/// - `core/stats.lastError` is always overwritten by the next error, so older
///   messages disappear unless they are copied out each poll.
/// - `core/transferred` reports per-file failures, but rclone only keeps the
///   most recent 100 completed transfers.
///
/// Records are deduplicated by their sanitized message because both feeds
/// usually surface the exact same failure.
#[derive(Debug, Default)]
struct ErrorCollector {
    seen: HashSet<String>,
    errors: Vec<RunError>,
    /// Highest cumulative error counter observed for this run. rclone limits
    /// the transferred history, so this hints where dropped errors existed.
    observed_total: u64,
}

impl ErrorCollector {
    fn set_total(&mut self, total: u64) {
        self.observed_total = self.observed_total.max(total);
    }

    /// Adds an error unless the message is empty or already known to this run.
    fn record(&mut self, message: Option<&str>, path: Option<&str>, at: &str) -> bool {
        let Some(message) = message else {
            return false;
        };
        let message = sanitize_error(message);
        if message.is_empty() || !self.seen.insert(message.clone()) {
            return false;
        }
        self.errors.push(RunError {
            message,
            path: path
                .filter(|path| !path.trim().is_empty())
                .map(str::to_string),
            at: at.to_string(),
        });
        if self.errors.len() > MAX_CAPTURED_ERRORS {
            self.errors.remove(0);
        }
        true
    }

    /// The newest `RECENT_ERRORS_PREVIEW` errors, in chronological order.
    fn preview(&self) -> Vec<RunError> {
        let len = self.errors.len();
        if len <= RECENT_ERRORS_PREVIEW {
            self.errors.clone()
        } else {
            self.errors[len - RECENT_ERRORS_PREVIEW..].to_vec()
        }
    }

    /// Full captured list, moving it out of the collector.
    fn take(&mut self) -> Vec<RunError> {
        std::mem::take(&mut self.errors)
    }
}

/// RFC3339 timestamp for a millisecond unix epoch, falling back to now.
fn timestamp_to_rfc3339(timestamp_ms: Option<u64>) -> String {
    timestamp_ms
        .and_then(|millis| i64::try_from(millis).ok())
        .and_then(DateTime::from_timestamp_millis)
        .map(|time| time.to_rfc3339())
        .unwrap_or_else(|| Utc::now().to_rfc3339())
}

pub struct JobRunner {
    supervisor: Supervisor,
    run_store: SharedJobRunStore,
    settings: SharedSettingsStore,
    active_runs: RwLock<HashMap<String, ActiveRun>>,
    /// One active run per job id.
    active_jobs: RwLock<HashMap<String, String>>,
    emitter: Option<StatusEmitter>,
    notifier: Option<FinishedNotifier>,
}

impl JobRunner {
    pub fn new(
        supervisor: Supervisor,
        run_store: SharedJobRunStore,
        settings: SharedSettingsStore,
        emitter: Option<StatusEmitter>,
        notifier: Option<FinishedNotifier>,
    ) -> Self {
        JobRunner {
            supervisor,
            run_store,
            settings,
            active_runs: RwLock::new(HashMap::new()),
            active_jobs: RwLock::new(HashMap::new()),
            emitter,
            notifier,
        }
    }

    fn emit<T: serde::Serialize>(&self, event: &str, payload: &T) {
        if let Some(emitter) = &self.emitter {
            if let Ok(value) = serde_json::to_value(payload) {
                emitter(event, value);
            }
        }
    }

    fn notify(&self, run: &JobRun) {
        if let Some(notifier) = &self.notifier {
            notifier(run);
        }
    }

    pub async fn any_active(&self) -> bool {
        !self.active_runs.read().await.is_empty()
    }

    pub async fn is_job_active(&self, job_id: &str) -> bool {
        self.active_jobs.read().await.contains_key(job_id)
    }

    /// Starts a run and spawns the monitor task. Only one run per job is
    /// allowed; a second request returns an error instead of overlapping.
    pub async fn run(
        self: &Arc<Self>,
        job: &SyncJob,
        trigger: RunTrigger,
    ) -> Result<JobRun, AppError> {
        let run_id = uuid::Uuid::new_v4().to_string();
        let started_at = Utc::now().to_rfc3339();

        {
            let mut jobs = self.active_jobs.write().await;
            if jobs.contains_key(&job.id) {
                return Err(AppError::Job(format!(
                    "job '{}' is already running",
                    job.name
                )));
            }
            jobs.insert(job.id.clone(), run_id.clone());
        }

        let initial_run = JobRun {
            run_id: run_id.clone(),
            job_id: job.id.clone(),
            job_name: job.name.clone(),
            trigger,
            started_at: started_at.clone(),
            finished_at: None,
            status: JobRunStatus::Running,
            error: None,
            bytes_transferred: 0,
            files_transferred: 0,
            errors: Vec::new(),
        };

        if let Err(error) = self.run_store.upsert(initial_run.clone()).await {
            self.release_reservation(&job.id, &run_id).await;
            return Err(error);
        }

        self.emit(
            "job:update",
            &JobUpdateEvent {
                run_id: run_id.clone(),
                job_id: job.id.clone(),
                status: JobRunStatus::Running,
                stats: None,
            },
        );

        let api = match self.supervisor.ensure_api().await {
            Ok(api) => api,
            Err(error) => {
                self.record_start_failure(initial_run, error.to_string())
                    .await;
                return Err(error);
            }
        };

        let settings = self.settings.get();
        let bandwidth = if job.options.bandwidth.trim().is_empty() {
            settings.bandwidth_limit.trim().to_string()
        } else {
            job.options.bandwidth.trim().to_string()
        };
        let options = SyncRunOptions {
            dry_run: job.options.dry_run,
            allow_deletes: job.options.allow_deletes,
            bandwidth,
            excludes: job.options.excludes.clone(),
            group: run_id.clone(),
        };

        let direction = match job.direction {
            crate::model::job::SyncDirection::Sync => "sync",
            crate::model::job::SyncDirection::Copy => "copy",
            crate::model::job::SyncDirection::Move => "move",
        };

        let start = match api
            .start_sync(direction, &job.source, &job.destination, &options)
            .await
        {
            Ok(value) => value,
            Err(error) => {
                self.record_start_failure(initial_run, error.to_string())
                    .await;
                return Err(error);
            }
        };

        let rclone_job_id = match start.get("jobid").and_then(Value::as_u64) {
            Some(job_id) => job_id,
            None => {
                let error = AppError::Job("rclone did not return a job id".to_string());
                self.record_start_failure(initial_run, error.to_string())
                    .await;
                return Err(error);
            }
        };
        let execute_id = start
            .get("executeId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if execute_id.is_empty() {
            let error = AppError::Job("rclone did not return an execute id".to_string());
            self.record_start_failure(initial_run, error.to_string())
                .await;
            return Err(error);
        }

        let context = ActiveRun {
            run_id: run_id.clone(),
            job_id: job.id.clone(),
            job_name: job.name.clone(),
            trigger,
            started_at,
            rclone_job_id,
            execute_id,
            group: run_id.clone(),
            cancelled: false,
            errors: Arc::new(Mutex::new(ErrorCollector::default())),
        };

        {
            let mut active = self.active_runs.write().await;
            active.insert(run_id.clone(), context.clone());
        }

        let runner = Arc::clone(self);
        tokio::spawn(async move {
            runner.monitor(context).await;
        });

        Ok(initial_run)
    }

    async fn release_reservation(&self, job_id: &str, run_id: &str) {
        let mut jobs = self.active_jobs.write().await;
        if jobs.get(job_id).map(String::as_str) == Some(run_id) {
            jobs.remove(job_id);
        }
    }

    async fn record_start_failure(&self, mut run: JobRun, error: String) {
        self.release_reservation(&run.job_id, &run.run_id).await;
        run.status = JobRunStatus::Failed;
        run.finished_at = Some(Utc::now().to_rfc3339());
        run.error = Some(sanitize_error(&error));
        let _ = self.run_store.upsert(run.clone()).await;
        self.emit(
            "job:finished",
            &JobFinishedEvent {
                run_id: run.run_id.clone(),
                job_id: run.job_id.clone(),
                status: run.status,
            },
        );
        self.notify(&run);
    }

    async fn monitor(self: Arc<Self>, context: ActiveRun) {
        let mut consecutive_failures = 0_u32;

        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;

            let api = match self.supervisor.ensure_api().await {
                Ok(api) => {
                    consecutive_failures = 0;
                    api
                }
                Err(_) => {
                    consecutive_failures += 1;
                    if consecutive_failures >= 3 {
                        self.finalize(
                            &context,
                            JobRunStatus::Failed,
                            Some("lost contact with rclone".to_string()),
                            None,
                        )
                        .await;
                        return;
                    }
                    continue;
                }
            };

            let status = match api.job_status(context.rclone_job_id).await {
                Ok(status) => {
                    consecutive_failures = 0;
                    status
                }
                Err(_) => {
                    consecutive_failures += 1;
                    if consecutive_failures >= 3 {
                        self.finalize(
                            &context,
                            JobRunStatus::Failed,
                            Some("rclone is no longer reporting this job".to_string()),
                            None,
                        )
                        .await;
                        return;
                    }
                    continue;
                }
            };

            let execute_id = status
                .get("executeId")
                .and_then(Value::as_str)
                .unwrap_or("");
            if !execute_id.is_empty() && execute_id != context.execute_id.as_str() {
                self.finalize(
                    &context,
                    JobRunStatus::Failed,
                    Some("rclone restarted while this run was active".to_string()),
                    None,
                )
                .await;
                return;
            }

            let finished = status
                .get("finished")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let success = status
                .get("success")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let rclone_error = status
                .get("error")
                .and_then(Value::as_str)
                .filter(|error| !error.is_empty())
                .map(str::to_string);

            // Stats are scoped to this run's group so concurrent runs do not
            // pollute each other (rclone sums all groups by default).
            let stats = match api.stats(Some(&context.group)).await {
                Ok(value) => parse_stats(&value),
                Err(_) => None,
            };

            capture_errors(&context, stats.as_ref(), &api).await;

            if finished {
                let cancelled = self.is_cancelled(&context.run_id).await;
                let (final_status, error) = if cancelled {
                    (JobRunStatus::Cancelled, None)
                } else if success {
                    (JobRunStatus::Success, None)
                } else {
                    (
                        JobRunStatus::Failed,
                        rclone_error.or_else(|| Some("rclone reported a failure".to_string())),
                    )
                };
                self.finalize(&context, final_status, error, stats).await;
                return;
            }

            self.emit(
                "job:update",
                &JobUpdateEvent {
                    run_id: context.run_id.clone(),
                    job_id: context.job_id.clone(),
                    status: JobRunStatus::Running,
                    stats: with_recent_errors(&context, stats),
                },
            );
        }
    }

    async fn is_cancelled(&self, run_id: &str) -> bool {
        self.active_runs
            .read()
            .await
            .get(run_id)
            .map(|run| run.cancelled)
            .unwrap_or(false)
    }

    /// Removes the run from the active maps and writes exactly one terminal
    /// record. If another caller already finalized the run this is a no-op.
    async fn finalize(
        &self,
        context: &ActiveRun,
        status: JobRunStatus,
        error: Option<String>,
        stats: Option<TransferStats>,
    ) {
        let removed = {
            let mut active = self.active_runs.write().await;
            active.remove(&context.run_id)
        };
        if removed.is_none() {
            return;
        }
        self.release_reservation(&context.job_id, &context.run_id)
            .await;

        let captured_errors = context
            .errors
            .lock()
            .map(|mut collector| collector.take())
            .unwrap_or_default();

        let run = JobRun {
            run_id: context.run_id.clone(),
            job_id: context.job_id.clone(),
            job_name: context.job_name.clone(),
            trigger: context.trigger,
            started_at: context.started_at.clone(),
            finished_at: Some(Utc::now().to_rfc3339()),
            status,
            error: error.map(|error| sanitize_error(&error)),
            bytes_transferred: stats
                .as_ref()
                .map(|stats| stats.bytes_transferred)
                .unwrap_or(0),
            files_transferred: stats
                .as_ref()
                .map(|stats| stats.files_transferred)
                .unwrap_or(0),
            errors: captured_errors,
        };

        let _ = self.run_store.upsert(run.clone()).await;
        self.emit(
            "job:finished",
            &JobFinishedEvent {
                run_id: run.run_id.clone(),
                job_id: run.job_id.clone(),
                status: run.status,
            },
        );
        self.notify(&run);
    }

    /// Marks a run as cancelled and asks rclone to stop it. The monitor task
    /// owns the terminal transition so a late `job/status` poll cannot
    /// overwrite the cancellation with a success/failure result.
    pub async fn cancel(self: &Arc<Self>, run_id: &str) -> Result<(), AppError> {
        let context = {
            let active = self.active_runs.read().await;
            active.get(run_id).cloned()
        };
        let Some(context) = context else {
            return Err(AppError::Job("run is not active".to_string()));
        };

        let api = self.supervisor.ensure_api().await?;
        let status = api
            .job_status(context.rclone_job_id)
            .await
            .map_err(|_| AppError::Job("run is no longer active".to_string()))?;

        if status
            .get("finished")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err(AppError::Job("run has already finished".to_string()));
        }
        if status.get("executeId").and_then(Value::as_str) != Some(context.execute_id.as_str()) {
            return Err(AppError::Job("run is no longer active".to_string()));
        }

        let marked = {
            let mut active = self.active_runs.write().await;
            match active.get_mut(run_id) {
                Some(run) => {
                    run.cancelled = true;
                    true
                }
                None => false,
            }
        };
        if !marked {
            return Err(AppError::Job("run is no longer active".to_string()));
        }

        if let Err(error) = api.stop_job(context.rclone_job_id).await {
            if let Some(run) = self.active_runs.write().await.get_mut(run_id) {
                run.cancelled = false;
            }
            return Err(error);
        }

        // Safety net for a job that never reports `finished` after `job/stop`.
        let runner = Arc::clone(self);
        let context = context.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(10)).await;
            runner
                .finalize(&context, JobRunStatus::Cancelled, None, None)
                .await;
        });

        Ok(())
    }

    /// Finalizes every in-flight run when the application is exiting.
    pub async fn shutdown_active(&self, message: &str) {
        let contexts: Vec<ActiveRun> = {
            let mut active = self.active_runs.write().await;
            active.drain().map(|(_, run)| run).collect()
        };
        self.active_jobs.write().await.clear();

        for context in contexts {
            let run = JobRun {
                run_id: context.run_id,
                job_id: context.job_id,
                job_name: context.job_name,
                trigger: context.trigger,
                started_at: context.started_at,
                finished_at: Some(Utc::now().to_rfc3339()),
                status: JobRunStatus::Failed,
                error: Some(sanitize_error(message)),
                bytes_transferred: 0,
                files_transferred: 0,
                errors: Vec::new(),
            };
            let _ = self.run_store.upsert(run).await;
        }
    }
}

fn sanitize_error(message: &str) -> String {
    let compact = message.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut result: String = compact.chars().take(1000).collect();
    if compact.chars().count() > 1000 {
        result.push('…');
    }
    result
}

/// Polls `core/transferred` for this run's group and merges per-file failures
/// plus the newest `lastError` snapshot into the run's shared error list, so
/// failures stay visible even after rclone overwrites or evicts them from its
/// own history.
async fn capture_errors(context: &ActiveRun, stats: Option<&TransferStats>, api: &RcloneApi) {
    if let Some(stats) = stats {
        if let Ok(mut collector) = context.errors.lock() {
            collector.set_total(stats.errors);
            if let Some(last) = stats.last_error.as_deref() {
                collector.record(Some(last), None, &Utc::now().to_rfc3339());
            }
        }
    }

    let Ok(value) = api.transferred(Some(&context.group)).await else {
        return;
    };
    let Ok(mut collector) = context.errors.lock() else {
        return;
    };
    for failure in parse_transferred(&value) {
        let at = timestamp_to_rfc3339(failure.timestamp_ms);
        collector.record(Some(&failure.error), Some(&failure.name), &at);
    }
}

/// Copies the newest captured errors into the live stats snapshot so the UI
/// can render them without another query.
fn with_recent_errors(context: &ActiveRun, stats: Option<TransferStats>) -> Option<TransferStats> {
    let mut stats = stats?;
    if let Ok(collector) = context.errors.lock() {
        stats.recent_errors = collector.preview();
    }
    Some(stats)
}

pub(crate) fn parse_stats(stats: &Value) -> Option<TransferStats> {
    let bytes_total = stats.get("totalBytes").and_then(Value::as_u64).unwrap_or(0);
    let bytes_transferred = stats.get("bytes").and_then(Value::as_u64).unwrap_or(0);
    let speed = stats.get("speed").and_then(Value::as_f64).unwrap_or(0.0);
    let eta_seconds = stats.get("eta").and_then(|value| {
        value
            .as_u64()
            .or_else(|| value.as_f64().map(|seconds| seconds.max(0.0) as u64))
    });
    let files_transferred = stats.get("transfers").and_then(Value::as_u64).unwrap_or(0);
    let errors = stats.get("errors").and_then(Value::as_u64).unwrap_or(0);
    let last_error = stats
        .get("lastError")
        .and_then(Value::as_str)
        .filter(|error| !error.is_empty())
        .map(str::to_string);
    let current_file = stats
        .get("transferring")
        .and_then(Value::as_array)
        .and_then(|transfers| transfers.first())
        .and_then(|file| file.get("name"))
        .and_then(Value::as_str)
        .map(str::to_string);

    Some(TransferStats {
        bytes_total,
        bytes_transferred,
        speed,
        eta_seconds,
        current_file,
        files_transferred,
        errors,
        last_error,
        recent_errors: Vec::new(),
    })
}

pub type SharedJobRunner = Arc<JobRunner>;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_scoped_stats() {
        let value = json!({
            "bytes": 2048,
            "totalBytes": 4096,
            "speed": 512.0,
            "eta": 4,
            "transfers": 3,
            "errors": 1,
            "lastError": "one file failed",
            "transferring": [{ "name": "a.txt" }]
        });
        let stats = parse_stats(&value).unwrap();
        assert_eq!(stats.bytes_transferred, 2048);
        assert_eq!(stats.bytes_total, 4096);
        assert_eq!(stats.eta_seconds, Some(4));
        assert_eq!(stats.files_transferred, 3);
        assert_eq!(stats.errors, 1);
        assert_eq!(stats.last_error.as_deref(), Some("one file failed"));
        assert_eq!(stats.current_file.as_deref(), Some("a.txt"));
    }

    #[test]
    fn handles_missing_optional_stats() {
        let stats = parse_stats(&json!({ "eta": null })).unwrap();
        assert_eq!(stats.bytes_total, 0);
        assert_eq!(stats.eta_seconds, None);
        assert_eq!(stats.current_file, None);
        assert_eq!(stats.last_error, None);
    }

    #[test]
    fn error_messages_are_compact_and_bounded() {
        let long = "first\nsecond\tthird ".repeat(400);
        let sanitized = sanitize_error(&long);
        assert!(sanitized.starts_with("first second third"));
        assert!(!sanitized.contains('\n'));
        assert!(sanitized.chars().count() <= 1001);
    }

    #[test]
    fn collector_dedupes_by_message_and_skips_empty() {
        let mut collector = ErrorCollector::default();
        assert!(collector.record(Some("boom one"), Some("a.txt"), "t1"));
        assert!(!collector.record(Some("boom one"), None, "t2"));
        assert!(!collector.record(Some(""), None, "t3"));
        assert!(!collector.record(None, Some("a.txt"), "t4"));
        assert!(collector.record(Some("boom two"), None, "t5"));
        assert_eq!(collector.errors.len(), 2);
        let captured = &collector.errors[0];
        assert_eq!(captured.path.as_deref(), Some("a.txt"));
        assert_eq!(collector.errors[1].path, None);
    }

    #[test]
    fn collector_keeps_the_most_recent_errors_when_capped() {
        let mut collector = ErrorCollector::default();
        let overflow = MAX_CAPTURED_ERRORS + 10;
        for index in 0..overflow {
            collector.record(Some(&format!("error {index}")), None, "t");
        }
        assert_eq!(collector.errors.len(), MAX_CAPTURED_ERRORS);
        let oldest_expected = "error 10".to_string();
        assert_eq!(
            collector.errors.first().map(|error| error.message.as_str()),
            Some(oldest_expected.as_str())
        );
        let newest_expected = format!("error {}", overflow - 1);
        assert_eq!(
            collector.errors.last().map(|error| error.message.as_str()),
            Some(newest_expected.as_str())
        );
        assert_eq!(collector.preview().len(), RECENT_ERRORS_PREVIEW);
        assert!(collector.errors.len() > collector.preview().len());
        assert_eq!(collector.take().len(), MAX_CAPTURED_ERRORS);
        assert!(collector.errors.is_empty());
    }

    #[test]
    fn collector_totals_only_grow() {
        let mut collector = ErrorCollector::default();
        collector.set_total(3);
        collector.set_total(9);
        collector.set_total(1);
        assert_eq!(collector.observed_total, 9);
    }

    #[test]
    fn timestamps_convert_and_fall_back_to_now() {
        assert!(timestamp_to_rfc3339(Some(0)).contains("1970"));
        assert!(!timestamp_to_rfc3339(None).is_empty());
        assert!(!timestamp_to_rfc3339(Some(u64::MAX)).is_empty());
    }
}
