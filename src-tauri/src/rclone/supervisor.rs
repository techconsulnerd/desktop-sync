use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{interval, sleep, Instant};

use crate::error::AppError;
use crate::rclone::api::RcloneApi;
use crate::rclone::process::cancelled;
use crate::rclone::sidecar::{RcloneSidecar, SpawnProgress};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RcloneVersion {
    pub version: String,
    pub os: String,
    pub arch: String,
    #[serde(default)]
    pub os_version: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SidecarStatus {
    pub running: bool,
    pub version: Option<RcloneVersion>,
    pub last_error: Option<String>,
}

type ApiReply = oneshot::Sender<Result<RcloneApi, AppError>>;
type Completion = Option<Result<(), AppError>>;
/// Launchers run on the blocking thread pool (`spawn_blocking`) because
/// `RcloneSidecar::spawn_with` may download the first-run sidecar with
/// `reqwest::blocking`, which must never execute on an async runtime worker.
/// The progress callback lets the launcher surface download statuses.
pub type LaunchFn =
    dyn for<'a> Fn(SpawnProgress<'a>) -> Result<RcloneSidecar, AppError> + Send + Sync;
pub type Launcher = Arc<LaunchFn>;
type StatusSink = Arc<dyn Fn(SidecarStatus) + Send + Sync>;
type PrepareFn = Box<dyn FnOnce() -> Result<(), AppError> + Send + 'static>;

enum Control {
    /// Stop current rclone, run `prepare` off-runtime, restart, and reply.
    RestartWith {
        prepare: PrepareFn,
        reply: oneshot::Sender<Result<(), AppError>>,
    },
}

#[derive(Clone)]
pub struct Supervisor {
    requests: mpsc::Sender<ApiReply>,
    control: mpsc::Sender<Control>,
    stop: watch::Sender<bool>,
    status: watch::Receiver<SidecarStatus>,
    done: watch::Receiver<Completion>,
}

pub struct SupervisorWorker {
    requests: mpsc::Receiver<ApiReply>,
    control: mpsc::Receiver<Control>,
    stop: watch::Receiver<bool>,
    status: watch::Sender<SidecarStatus>,
    done: watch::Sender<Completion>,
    child: Option<RcloneSidecar>,
    launch: Launcher,
    readiness_deadline: Duration,
}

fn stopping() -> AppError {
    AppError::Sidecar("application is shutting down".to_string())
}

impl Supervisor {
    pub fn new() -> (Self, SupervisorWorker) {
        Self::with_launcher(Arc::new(RcloneSidecar::spawn_with))
    }

    pub fn with_launcher(launch: Launcher) -> (Self, SupervisorWorker) {
        let (requests_tx, requests_rx) = mpsc::channel(64);
        let (control_tx, control_rx) = mpsc::channel(16);
        let (stop_tx, stop_rx) = watch::channel(false);
        let (status_tx, status_rx) = watch::channel(SidecarStatus {
            running: false,
            version: None,
            last_error: None,
        });
        let (done_tx, done_rx) = watch::channel(None);
        (
            Self {
                requests: requests_tx,
                control: control_tx,
                stop: stop_tx,
                status: status_rx,
                done: done_rx,
            },
            SupervisorWorker {
                requests: requests_rx,
                control: control_rx,
                stop: stop_rx,
                status: status_tx,
                done: done_tx,
                child: None,
                launch,
                readiness_deadline: Duration::from_secs(15),
            },
        )
    }

    pub fn status(&self) -> SidecarStatus {
        self.status.borrow().clone()
    }

    pub async fn ensure_api(&self) -> Result<RcloneApi, AppError> {
        let mut stop = self.stop.subscribe();
        let (reply_tx, reply_rx) = oneshot::channel();
        tokio::select! {
            biased;
            _ = cancelled(&mut stop) => Err(stopping()),
            result = async {
                self.requests.send(reply_tx).await
                    .map_err(|_| AppError::Sidecar("sidecar supervisor unavailable".to_string()))?;
                reply_rx.await
                    .map_err(|_| AppError::Sidecar("sidecar supervisor unavailable".to_string()))?
            } => result,
        }
    }

    /// Stop current rclone, restart with current launcher/settings, await ready.
    pub async fn restart(&self) -> Result<(), AppError> {
        self.restart_with(|| Ok(())).await?;
        self.ensure_api().await.map(|_| ())
    }

    /// Stop current rclone; run `prepare` on the blocking pool; restart.
    /// `prepare` must not require the app-owned rclone child to still run
    /// (it has been stopped first, e.g. Windows cannot replace a running exe).
    /// Preparation errors are returned; restart is attempted with whatever
    /// binary state remains, but callers must not claim update success.
    pub async fn restart_with<F>(&self, prepare: F) -> Result<(), AppError>
    where
        F: FnOnce() -> Result<(), AppError> + Send + 'static,
    {
        if *self.stop.borrow() {
            return Err(stopping());
        }
        let (reply_tx, reply_rx) = oneshot::channel();
        self.control
            .send(Control::RestartWith {
                prepare: Box::new(prepare),
                reply: reply_tx,
            })
            .await
            .map_err(|_| AppError::Sidecar("sidecar supervisor unavailable".to_string()))?;
        reply_rx
            .await
            .map_err(|_| AppError::Sidecar("sidecar restart unavailable".to_string()))?
    }

    pub fn begin_shutdown(&self) {
        self.stop.send_replace(true);
    }

    pub async fn shutdown(&self) -> Result<(), AppError> {
        self.begin_shutdown();
        let mut done = self.done.clone();
        loop {
            let result = done.borrow_and_update().clone();
            if let Some(result) = result {
                return result;
            }
            done.changed()
                .await
                .map_err(|_| AppError::Sidecar("sidecar cleanup unavailable".to_string()))?;
        }
    }
}

impl SupervisorWorker {
    pub fn set_launch(&mut self, launch: Launcher) {
        self.launch = launch;
    }

    fn publish(&self, sink: &StatusSink, version: Option<RcloneVersion>, error: Option<String>) {
        let status = SidecarStatus {
            running: version.is_some(),
            version,
            last_error: error,
        };
        self.status.send_replace(status.clone());
        sink(status);
    }

    async fn clear_child(&mut self) -> Result<(), AppError> {
        if let Some(child) = self.child.as_mut() {
            child.stop().await?;
        }
        self.child = None;
        Ok(())
    }

    async fn run_prepare(prepare: PrepareFn) -> Result<(), AppError> {
        match tokio::task::spawn_blocking(prepare).await {
            Ok(result) => result,
            Err(error) => Err(AppError::Sidecar(format!(
                "rclone restart preparation failed: {error}"
            ))),
        }
    }

    async fn start(&mut self, sink: &StatusSink) -> Result<(RcloneApi, RcloneVersion), AppError> {
        let mut last_error = AppError::Sidecar("cannot start rclone".to_string());
        for _ in 0..3 {
            if *self.stop.borrow() {
                return Err(stopping());
            }
            // The launcher (which may perform the first-run sidecar download
            // with blocking HTTP) must run off the async runtime; blocking
            // futures/HTTP on a tokio worker panics or starves other tasks.
            let launcher = self.launch.clone();
            let sink = sink.clone();
            let launched = tokio::task::spawn_blocking(move || {
                let progress = move |message: &str| {
                    sink(SidecarStatus {
                        running: false,
                        version: None,
                        last_error: Some(message.to_string()),
                    });
                };
                launcher(&progress)
            })
            .await;
            match launched {
                Ok(Ok(child)) => self.child = Some(child),
                Ok(Err(error)) => {
                    last_error = error;
                    continue;
                }
                Err(error) => {
                    last_error = AppError::Sidecar(format!("sidecar launch failed: {error}"));
                    continue;
                }
            }
            let child = self
                .child
                .as_ref()
                .ok_or_else(|| AppError::Sidecar("child unavailable".to_string()))?;
            let readiness = tokio::select! {
                biased;
                _ = cancelled(&mut self.stop) => Err(stopping()),
                result = child.wait_until_ready(self.readiness_deadline) => result,
            };
            let parsed = readiness.and_then(|value| {
                serde_json::from_value::<RcloneVersion>(value)
                    .map_err(|_| AppError::Sidecar("invalid rclone version response".to_string()))
                    .and_then(|version| {
                        if version.version.trim().is_empty() {
                            Err(AppError::Sidecar(
                                "invalid rclone version response".to_string(),
                            ))
                        } else {
                            Ok(version)
                        }
                    })
            });
            match parsed {
                Ok(version) if !*self.stop.borrow() => {
                    let api = RcloneApi::new(child.port, &child.user, &child.pass);
                    return Ok((api, version));
                }
                Ok(_) => last_error = stopping(),
                Err(error) => last_error = error,
            }
            self.clear_child().await?;
        }
        Err(last_error)
    }

    async fn wait_backoff(&mut self, error: &AppError, duration: Duration) -> bool {
        let delay = sleep(duration);
        tokio::pin!(delay);
        loop {
            tokio::select! {
                biased;
                _ = cancelled(&mut self.stop) => return false,
                _ = &mut delay => return true,
                request = self.requests.recv() => {
                    let Some(reply) = request else { return false; };
                    let _ = reply.send(Err(error.clone()));
                }
                control_msg = self.control.recv() => {
                    let Some(Control::RestartWith { prepare, reply }) = control_msg else { return false; };
                    let result = Self::run_prepare(prepare).await;
                    let _ = reply.send(result);
                    return true;
                }
            }
        }
    }

    async fn run_inner(&mut self, sink: &StatusSink) -> Result<(), AppError> {
        let mut backoff = Duration::from_secs(1);
        loop {
            if *self.stop.borrow() {
                return Ok(());
            }
            self.publish(sink, None, Some("rclone is starting".to_string()));
            match self.start(sink).await {
                Ok((api, version)) => {
                    if *self.stop.borrow() {
                        return Ok(());
                    }
                    self.publish(sink, Some(version), None);
                    let started = Instant::now();
                    let mut tick = interval(Duration::from_secs(5));
                    let mut restart_now = false;
                    loop {
                        tokio::select! {
                            biased;
                            _ = cancelled(&mut self.stop) => return Ok(()),
                            request = self.requests.recv() => {
                                let Some(reply) = request else { return Ok(()); };
                                if self.child.as_mut().is_some_and(|child| child.is_running()) {
                                    let _ = reply.send(Ok(api.clone()));
                                } else {
                                    let _ = reply.send(Err(AppError::Sidecar("rclone exited; retry after recovery".to_string())));
                                    break;
                                }
                            }
                            control_msg = self.control.recv() => {
                                let Some(Control::RestartWith { prepare, reply }) = control_msg else { return Ok(()); };
                                if let Err(error) = self.clear_child().await {
                                    let _ = reply.send(Err(error));
                                    continue;
                                }
                                let result = Self::run_prepare(prepare).await;
                                let _ = reply.send(result);
                                restart_now = true;
                                break;
                            }
                            _ = tick.tick() => {
                                if !self.child.as_mut().is_some_and(|child| child.is_running()) {
                                    break;
                                }
                            }
                        }
                    }
                    if restart_now {
                        continue;
                    }
                    self.clear_child().await?;
                    let error = AppError::Sidecar("rclone exited; waiting to restart".to_string());
                    self.publish(sink, None, Some(error.to_string()));
                    if started.elapsed() >= Duration::from_secs(5) {
                        backoff = Duration::from_secs(1);
                    }
                    if !self.wait_backoff(&error, backoff).await {
                        return Ok(());
                    }
                    backoff = (backoff * 2).min(Duration::from_secs(30));
                }
                Err(error) => {
                    if *self.stop.borrow() {
                        return Ok(());
                    }
                    if self.child.is_some() {
                        return Err(error);
                    }
                    self.publish(sink, None, Some(error.to_string()));
                    if !self.wait_backoff(&error, backoff).await {
                        return Ok(());
                    }
                    backoff = (backoff * 2).min(Duration::from_secs(30));
                }
            }
        }
    }

    pub async fn run(mut self, sink: StatusSink) {
        let result = self.run_inner(&sink).await;
        let cleanup = self.clear_child().await;
        let result = result.and(cleanup);
        self.publish(&sink, None, result.as_ref().err().map(ToString::to_string));
        self.requests.close();
        self.done.send_replace(Some(result));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::time::timeout;

    #[tokio::test]
    async fn concurrent_callers_share_one_child_and_shutdown_is_idempotent() {
        timeout(Duration::from_secs(10), async {
            let launches = Arc::new(AtomicUsize::new(0));
            let count = launches.clone();
            let (supervisor, worker) = Supervisor::with_launcher(Arc::new(move |_| {
                count.fetch_add(1, Ordering::SeqCst);
                crate::rclone::test_support::sidecar("sidecar")
            }));
            let events = Arc::new(std::sync::Mutex::new(Vec::new()));
            let captured = events.clone();
            let task = tokio::spawn(worker.run(Arc::new(move |status| {
                captured.lock().unwrap().push(status);
            })));
            let mut callers = tokio::task::JoinSet::new();
            for _ in 0..24 {
                let supervisor = supervisor.clone();
                callers.spawn(async move { supervisor.ensure_api().await });
            }
            while let Some(result) = callers.join_next().await {
                assert!(result.unwrap().is_ok());
            }
            let api = supervisor
                .ensure_api()
                .await
                .unwrap_or_else(|_| panic!("API unavailable"));
            assert_eq!(api.version().await.unwrap()["version"], "v-test");
            assert_eq!(launches.load(Ordering::SeqCst), 1);
            assert!(supervisor.status().running);
            assert!(events.lock().unwrap().last().unwrap().running);
            let (first, second) = tokio::join!(supervisor.shutdown(), supervisor.shutdown());
            first.unwrap();
            second.unwrap();
            task.await.unwrap();
            assert!(!supervisor.status().running);
            assert!(supervisor.ensure_api().await.is_err());
            assert_eq!(launches.load(Ordering::SeqCst), 1);
        })
        .await
        .expect("supervisor test timed out");
    }

    #[tokio::test]
    async fn restart_with_stops_runs_prepare_then_relaunches() {
        timeout(Duration::from_secs(10), async {
            let launches = Arc::new(AtomicUsize::new(0));
            let count = launches.clone();
            let (supervisor, worker) = Supervisor::with_launcher(Arc::new(move |_| {
                count.fetch_add(1, Ordering::SeqCst);
                crate::rclone::test_support::sidecar("sidecar")
            }));
            let task = tokio::spawn(worker.run(Arc::new(|_| {})));
            supervisor.ensure_api().await.unwrap();
            assert_eq!(launches.load(Ordering::SeqCst), 1);

            let prepared = Arc::new(AtomicUsize::new(0));
            let prepared_in_closure = prepared.clone();
            let launches_during_prepare = Arc::new(AtomicUsize::new(usize::MAX));
            let launches_seen = launches_during_prepare.clone();
            let launches_in_closure = launches.clone();
            supervisor
                .restart_with(move || {
                    prepared_in_closure.fetch_add(1, Ordering::SeqCst);
                    launches_seen
                        .store(launches_in_closure.load(Ordering::SeqCst), Ordering::SeqCst);
                    Ok(())
                })
                .await
                .unwrap();
            supervisor.ensure_api().await.unwrap();

            assert_eq!(prepared.load(Ordering::SeqCst), 1);
            assert_eq!(launches_during_prepare.load(Ordering::SeqCst), 1); // old child stopped first
            assert_eq!(launches.load(Ordering::SeqCst), 2); // respawned
            supervisor.shutdown().await.unwrap();
            task.await.unwrap();
        })
        .await
        .expect("restart test timed out");
    }

    #[tokio::test]
    async fn restart_with_failed_prepare_reports_error_but_restarts_previous_binary() {
        timeout(Duration::from_secs(10), async {
            let launches = Arc::new(AtomicUsize::new(0));
            let count = launches.clone();
            let (supervisor, worker) = Supervisor::with_launcher(Arc::new(move |_| {
                count.fetch_add(1, Ordering::SeqCst);
                crate::rclone::test_support::sidecar("sidecar")
            }));
            let task = tokio::spawn(worker.run(Arc::new(|_| {})));
            supervisor.ensure_api().await.unwrap();

            let error = supervisor
                .restart_with(|| Err(AppError::Sidecar("controlled prepare failure".to_string())))
                .await
                .unwrap_err();
            assert!(error.to_string().contains("controlled prepare failure"));
            supervisor.ensure_api().await.unwrap();
            assert_eq!(launches.load(Ordering::SeqCst), 2);
            supervisor.shutdown().await.unwrap();
            task.await.unwrap();
        })
        .await
        .expect("restart failure test timed out");
    }

    #[tokio::test]
    async fn shutdown_interrupts_readiness_without_publishing_a_late_client() {
        timeout(Duration::from_secs(10), async {
            let spawned = Arc::new(tokio::sync::Notify::new());
            let signal = spawned.clone();
            let (supervisor, worker) = Supervisor::with_launcher(Arc::new(move |_| {
                let child = crate::rclone::test_support::sidecar("hang");
                signal.notify_one();
                child
            }));
            let task = tokio::spawn(worker.run(Arc::new(|_| {})));
            spawned.notified().await;
            supervisor.shutdown().await.unwrap();
            task.await.unwrap();
            assert!(!supervisor.status().running);
            assert!(supervisor.ensure_api().await.is_err());
        })
        .await
        .expect("readiness cancellation test timed out");
    }

    #[tokio::test]
    async fn exited_child_is_recovered_by_the_same_worker() {
        timeout(Duration::from_secs(15), async {
            let launches = Arc::new(AtomicUsize::new(0));
            let count = launches.clone();
            let (supervisor, worker) = Supervisor::with_launcher(Arc::new(move |_| {
                count.fetch_add(1, Ordering::SeqCst);
                crate::rclone::test_support::sidecar("sidecar")
            }));
            let task = tokio::spawn(worker.run(Arc::new(|_| {})));
            let api = supervisor
                .ensure_api()
                .await
                .unwrap_or_else(|_| panic!("API unavailable"));
            let mut status = supervisor.status.clone();
            api.stats(None).await.unwrap();
            loop {
                status.changed().await.unwrap();
                if status.borrow_and_update().running && launches.load(Ordering::SeqCst) == 2 {
                    break;
                }
            }
            let replacement = supervisor
                .ensure_api()
                .await
                .unwrap_or_else(|_| panic!("recovery failed"));
            assert_eq!(replacement.version().await.unwrap()["version"], "v-test");
            assert_eq!(launches.load(Ordering::SeqCst), 2);
            supervisor.shutdown().await.unwrap();
            task.await.unwrap();
            assert_eq!(launches.load(Ordering::SeqCst), 2);
        })
        .await
        .expect("recovery test timed out");
    }

    #[tokio::test]
    async fn queued_callers_share_startup_failure_and_shutdown_interrupts_backoff() {
        timeout(Duration::from_secs(5), async {
            let launches = Arc::new(AtomicUsize::new(0));
            let count = launches.clone();
            let (supervisor, worker) = Supervisor::with_launcher(Arc::new(move |_| {
                count.fetch_add(1, Ordering::SeqCst);
                Err(AppError::Sidecar("controlled startup failure".to_string()))
            }));
            let mut callers = Vec::new();
            for _ in 0..16 {
                let (reply, result) = oneshot::channel();
                supervisor.requests.send(reply).await.unwrap();
                callers.push(result);
            }
            let task = tokio::spawn(worker.run(Arc::new(|_| {})));
            for result in callers {
                let error = result.await.unwrap().err().unwrap();
                assert!(error.to_string().contains("controlled startup failure"));
            }
            supervisor.shutdown().await.unwrap();
            task.await.unwrap();
            assert_eq!(launches.load(Ordering::SeqCst), 3);
        })
        .await
        .expect("startup failure test timed out");
    }

    #[test]
    fn test_new_state_initializes_correctly() {
        let (supervisor, _worker) = Supervisor::new();
        let status = supervisor.status();
        assert!(!status.running);
        assert!(status.version.is_none());
        assert!(status.last_error.is_none());
    }

    #[test]
    fn test_validate_rclone_version_deserialization() {
        let json = serde_json::json!({
            "version": "v1.67.0",
            "os": "linux",
            "arch": "amd64",
            "osVersion": "6.8.0"
        });
        let version: RcloneVersion = serde_json::from_value(json).unwrap();
        assert_eq!(version.version, "v1.67.0");
        assert_eq!(version.os, "linux");
        assert_eq!(version.arch, "amd64");
        assert_eq!(version.os_version, "6.8.0");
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
}
