use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::{oneshot, watch, Mutex};
use uuid::Uuid;

use crate::error::AppError;
use crate::opener::validate_auth_url;
use crate::rclone::process::{cancelled, stop_child};

const BEGIN: &str = "Paste the following into your remote machine --->";
const END: &str = "<---End paste";
const URL_MARKER: &str = "following link:";
const MAX_OUTPUT: usize = 1024 * 1024;
const MAX_STDERR_LINE: usize = 64 * 1024;

/// Receives the loopback consent URL as soon as rclone prints it, so the UI
/// can offer a manual link even when the host browser opener fails.
pub type AuthUrlSink = Arc<dyn Fn(&str) + Send + Sync>;

/// Resolves which rclone binary to launch (same source as the `rcd` sidecar).
pub type BinaryProvider = Arc<dyn Fn() -> Option<std::path::PathBuf> + Send + Sync>;

fn failure(message: &str) -> AppError {
    AppError::Rclone(message.to_string())
}

/// OAuth client credentials supplied by the user for one authorization flow.
///
/// Kept opaque (no `Debug`) so the client secret cannot accidentally be
/// included in diagnostics.
struct OAuthClientCredentials {
    client_id: String,
    client_secret: String,
}

impl OAuthClientCredentials {
    fn from_parts(
        client_id: Option<String>,
        client_secret: Option<String>,
    ) -> Result<Option<Self>, AppError> {
        let client_id = client_id.unwrap_or_default().trim().to_string();
        let client_secret = client_secret.unwrap_or_default().trim().to_string();
        match (client_id.is_empty(), client_secret.is_empty()) {
            (true, true) => Ok(None),
            (false, false) => Ok(Some(Self {
                client_id,
                client_secret,
            })),
            _ => Err(failure(
                "custom OAuth client requires both a client ID and a client secret",
            )),
        }
    }
}

fn client_env_keys(provider: &str) -> Result<(&'static str, &'static str), AppError> {
    match provider {
        "drive" => Ok(("RCLONE_DRIVE_CLIENT_ID", "RCLONE_DRIVE_CLIENT_SECRET")),
        "dropbox" => Ok(("RCLONE_DROPBOX_CLIENT_ID", "RCLONE_DROPBOX_CLIENT_SECRET")),
        _ => Err(failure("unsupported authorization provider")),
    }
}

/// Pass OAuth client credentials to `rclone authorize` through its
/// environment rather than argv, so the secret is not exposed in the process
/// command line. Inherited backend credentials are cleared first so the
/// wizard's values (including "use rclone's built-in client") are
/// authoritative.
fn apply_client_credentials(
    command: &mut Command,
    provider: &str,
    credentials: Option<&OAuthClientCredentials>,
) -> Result<(), AppError> {
    let (id_key, secret_key) = client_env_keys(provider)?;
    command.env_remove(id_key).env_remove(secret_key);
    if let Some(credentials) = credentials {
        command
            .env(id_key, &credentials.client_id)
            .env(secret_key, &credentials.client_secret);
    }
    Ok(())
}

fn strip_ansi(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(character) = chars.next() {
        if character == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            continue;
        }
        output.push(character);
    }
    output
}

/// Extracts the consent URL from rclone's stderr notice:
/// `Please go to the following link: http://127.0.0.1:53682/auth?state=…`
fn parse_auth_url(line: &str) -> Option<String> {
    let line = strip_ansi(line);
    let (_, rest) = line.rsplit_once(URL_MARKER)?;
    let candidate = rest.split_whitespace().next()?;
    validate_auth_url(candidate).ok()
}

async fn drain_stderr_with_url(
    mut stream: impl AsyncRead + Unpin,
    sink: &(dyn Fn(&str) + Send + Sync),
) -> Result<(), AppError> {
    let mut pending = Vec::new();
    let mut buffer = [0; 8192];
    let mut reported = false;
    loop {
        let count = stream
            .read(&mut buffer)
            .await
            .map_err(|_| failure("cannot read authorization diagnostics"))?;
        if count == 0 {
            break;
        }
        pending.extend_from_slice(&buffer[..count]);
        while let Some(end) = pending.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = pending.drain(..=end).collect();
            let url = if reported {
                None
            } else {
                parse_auth_url(&String::from_utf8_lossy(&line))
            };
            if let Some(url) = url {
                reported = true;
                sink(&url);
            }
        }
        if pending.len() > MAX_STDERR_LINE {
            pending.clear();
        }
    }
    let trailing = if reported {
        None
    } else {
        parse_auth_url(&String::from_utf8_lossy(&pending))
    };
    if let Some(url) = trailing {
        sink(&url);
    }
    Ok(())
}

fn parse_token(output: &[u8]) -> Result<String, AppError> {
    let text = std::str::from_utf8(output).map_err(|_| failure("invalid authorization output"))?;
    if text.matches(BEGIN).count() != 1 || text.matches(END).count() != 1 {
        return Err(failure("authorization did not produce one complete token"));
    }
    let (_, rest) = text
        .split_once(BEGIN)
        .ok_or_else(|| failure("authorization token missing"))?;
    let (payload, _) = rest
        .split_once(END)
        .ok_or_else(|| failure("authorization token incomplete"))?;
    let value: serde_json::Value =
        serde_json::from_str(payload.trim()).map_err(|_| failure("invalid authorization token"))?;
    if value
        .get("access_token")
        .and_then(|v| v.as_str())
        .is_none_or(|token| token.trim().is_empty())
    {
        return Err(failure("authorization access token missing"));
    }
    Ok(value.to_string())
}

async fn read_output(mut stream: impl AsyncRead + Unpin) -> Result<Vec<u8>, AppError> {
    let mut output = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        let count = stream
            .read(&mut buffer)
            .await
            .map_err(|_| failure("cannot read authorization output"))?;
        if count == 0 {
            return Ok(output);
        }
        if output.len() + count > MAX_OUTPUT {
            return Err(failure("authorization output exceeded limit"));
        }
        output.extend_from_slice(&buffer[..count]);
    }
}

struct Outcome {
    result: Result<String, AppError>,
    cleanup: Result<(), AppError>,
}

async fn run_command(
    mut command: Command,
    mut cancel: watch::Receiver<bool>,
    deadline: Duration,
    sink: AuthUrlSink,
) -> Outcome {
    if *cancel.borrow() {
        return Outcome {
            result: Err(failure("authorization cancelled")),
            cleanup: Ok(()),
        };
    }
    let child = command
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(_) => {
            return Outcome {
                result: Err(failure("cannot start authorization")),
                cleanup: Ok(()),
            }
        }
    };
    let result = match (child.stdout.take(), child.stderr.take()) {
        (Some(stdout), Some(mut stderr)) => {
            let operation = async {
                let drain = drain_stderr_with_url(&mut stderr, sink.as_ref());
                let wait = async {
                    child
                        .wait()
                        .await
                        .map_err(|_| failure("cannot wait for authorization"))
                };
                let (output, _, status) = tokio::try_join!(read_output(stdout), drain, wait)?;
                if !status.success() {
                    return Err(failure(
                        "authorization process failed; retry browser sign-in",
                    ));
                }
                parse_token(&output)
            };
            tokio::select! {
                biased;
                _ = cancelled(&mut cancel) => Err(failure("authorization cancelled")),
                result = tokio::time::timeout(deadline, operation) => {
                    result.unwrap_or_else(|_| Err(failure("authorization timed out")))
                }
            }
        }
        _ => Err(failure("cannot capture authorization output")),
    };
    let cleanup = stop_child(&mut child).await;
    let result = match &cleanup {
        Ok(()) => result,
        Err(error) => Err(error.clone()),
    };
    Outcome { result, cleanup }
}

type Completion = Option<Result<(), AppError>>;

struct ActiveSession {
    id: Uuid,
    cancel: watch::Sender<bool>,
    done: watch::Receiver<Completion>,
}

#[derive(Default)]
struct Sessions {
    active: Option<ActiveSession>,
    used: HashSet<Uuid>,
    cleanup_error: Option<AppError>,
}

#[derive(Clone)]
pub struct AuthorizationManager {
    sessions: Arc<Mutex<Sessions>>,
    stopping: Arc<AtomicBool>,
    binary_provider: Arc<std::sync::RwLock<BinaryProvider>>,
}

impl Default for AuthorizationManager {
    fn default() -> Self {
        Self {
            sessions: Arc::new(Mutex::new(Sessions::default())),
            stopping: Arc::new(AtomicBool::new(false)),
            binary_provider: Arc::new(std::sync::RwLock::new(Arc::new(|| {
                crate::rclone::sidecar::resolve_binary(
                    crate::settings::RcloneSource::Bundled,
                    "",
                    None,
                )
            }))),
        }
    }
}

async fn wait_done(mut done: watch::Receiver<Completion>) -> Result<(), AppError> {
    loop {
        let result = done.borrow_and_update().clone();
        if let Some(result) = result {
            return result;
        }
        done.changed()
            .await
            .map_err(|_| failure("authorization cleanup unavailable"))?;
    }
}

impl AuthorizationManager {
    pub fn set_binary_provider(&self, provider: BinaryProvider) {
        if let Ok(mut current) = self.binary_provider.write() {
            *current = provider;
        }
    }

    pub async fn is_active(&self) -> bool {
        self.sessions.lock().await.active.is_some()
    }

    pub async fn authorize(
        &self,
        provider: &str,
        client_id: Option<String>,
        client_secret: Option<String>,
        request_id: &str,
        sink: AuthUrlSink,
    ) -> Result<String, AppError> {
        // Validate the provider before handling any credentials.
        client_env_keys(provider)?;
        let credentials = OAuthClientCredentials::from_parts(client_id, client_secret)?;
        let binary_provider = self
            .binary_provider
            .read()
            .map(|provider| provider.clone())
            .map_err(|_| failure("rclone binary resolver unavailable"))?;
        let binary = binary_provider().ok_or_else(|| failure("rclone binary not found"))?;
        let mut command = Command::new(binary);
        command
            .arg("authorize")
            .arg(provider)
            // The app opens the consent URL itself (see `opener`): rclone's
            // own opener inherits the AppImage environment on Linux and fails
            // silently there. This flag makes rclone print the link instead.
            .arg("--auth-no-open-browser");
        apply_client_credentials(&mut command, provider, credentials.as_ref())?;
        // Suppress the console window this console-subsystem binary would
        // otherwise allocate on Windows (same as the rcd sidecar spawn).
        crate::rclone::sidecar::prevent_console_window(&mut command);
        self.authorize_command(request_id, command, Duration::from_secs(300), sink)
            .await
    }

    async fn authorize_command(
        &self,
        request_id: &str,
        command: Command,
        deadline: Duration,
        sink: AuthUrlSink,
    ) -> Result<String, AppError> {
        let id =
            Uuid::parse_str(request_id).map_err(|_| failure("invalid authorization request ID"))?;
        let mut sessions = self.sessions.lock().await;
        if self.stopping.load(Ordering::SeqCst) {
            return Err(failure("application is shutting down"));
        }
        if sessions.cleanup_error.is_some() {
            return Err(failure("authorization cleanup failed; restart application"));
        }
        if sessions.used.contains(&id) {
            return Err(failure("authorization request cancelled or already used"));
        }
        if sessions.active.is_some() {
            return Err(failure("authorization already in progress"));
        }
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let (done_tx, done_rx) = watch::channel(None);
        let (result_tx, result_rx) = oneshot::channel();
        sessions.used.insert(id);
        sessions.active = Some(ActiveSession {
            id,
            cancel: cancel_tx,
            done: done_rx,
        });
        let manager = self.clone();
        tokio::spawn(async move {
            let outcome = run_command(command, cancel_rx, deadline, sink).await;
            let mut sessions = manager.sessions.lock().await;
            let cancelled = manager.stopping.load(Ordering::SeqCst)
                || sessions
                    .active
                    .as_ref()
                    .is_some_and(|active| *active.cancel.borrow());
            if let Err(error) = &outcome.cleanup {
                sessions.cleanup_error = Some(error.clone());
            }
            let result = if cancelled {
                Err(failure("authorization cancelled"))
            } else {
                outcome.result
            };
            sessions.active = None;
            done_tx.send_replace(Some(outcome.cleanup));
            let _ = result_tx.send(result);
        });
        drop(sessions);
        result_rx
            .await
            .map_err(|_| failure("authorization session unavailable"))?
    }

    pub async fn cancel(&self, request_id: &str) -> Result<(), AppError> {
        let id =
            Uuid::parse_str(request_id).map_err(|_| failure("invalid authorization request ID"))?;
        let done = {
            let mut sessions = self.sessions.lock().await;
            sessions.used.insert(id);
            sessions
                .active
                .as_ref()
                .filter(|active| active.id == id)
                .map(|active| {
                    active.cancel.send_replace(true);
                    active.done.clone()
                })
        };
        match done {
            Some(done) => wait_done(done).await,
            None => Ok(()),
        }
    }

    pub fn begin_shutdown(&self) {
        self.stopping.store(true, Ordering::SeqCst);
    }

    pub async fn shutdown(&self) -> Result<(), AppError> {
        self.begin_shutdown();
        let done = {
            let sessions = self.sessions.lock().await;
            if let Some(error) = &sessions.cleanup_error {
                return Err(error.clone());
            }
            sessions.active.as_ref().map(|active| {
                active.cancel.send_replace(true);
                active.done.clone()
            })
        };
        match done {
            Some(done) => wait_done(done).await,
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rclone::test_support;
    use tokio::time::timeout;

    fn silent_sink() -> AuthUrlSink {
        Arc::new(|_| {})
    }

    #[tokio::test]
    async fn authorization_checks_exit_status_and_drains_stderr() {
        timeout(Duration::from_secs(10), async {
            for mode in ["success", "stderr-pressure", "failure", "oversize"] {
                let (_keepalive, cancel) = watch::channel(false);
                let outcome = run_command(
                    test_support::command(mode),
                    cancel,
                    Duration::from_secs(3),
                    silent_sink(),
                )
                .await;
                outcome.cleanup.unwrap();
                match mode {
                    "success" | "stderr-pressure" => {
                        let value: serde_json::Value =
                            serde_json::from_str(&outcome.result.unwrap()).unwrap();
                        assert_eq!(value["access_token"], "dummy-process-token");
                    }
                    "failure" => assert!(outcome
                        .result
                        .unwrap_err()
                        .to_string()
                        .contains("process failed")),
                    "oversize" => assert!(outcome
                        .result
                        .unwrap_err()
                        .to_string()
                        .contains("exceeded limit")),
                    _ => unreachable!(),
                }
            }
        })
        .await
        .expect("authorization process test timed out");
    }

    #[tokio::test]
    async fn timeout_covers_process_completion_even_after_token_output() {
        timeout(Duration::from_secs(5), async {
            let (_keepalive, cancel) = watch::channel(false);
            let outcome = run_command(
                test_support::command("hang-after-output"),
                cancel,
                Duration::from_millis(500),
                silent_sink(),
            )
            .await;
            outcome.cleanup.unwrap();
            assert!(outcome
                .result
                .unwrap_err()
                .to_string()
                .contains("timed out"));
        })
        .await
        .expect("authorization timeout test timed out");
    }

    #[tokio::test]
    async fn cancellation_is_request_scoped_and_releases_the_slot_after_cleanup() {
        timeout(Duration::from_secs(10), async {
            let manager = AuthorizationManager::default();
            let id = Uuid::new_v4().to_string();
            let other = Uuid::new_v4().to_string();
            let runner = manager.clone();
            let runner_id = id.clone();
            let pending = tokio::spawn(async move {
                runner
                    .authorize_command(
                        &runner_id,
                        test_support::command("hang"),
                        Duration::from_secs(30),
                        silent_sink(),
                    )
                    .await
            });
            loop {
                if manager.sessions.lock().await.active.is_some() {
                    break;
                }
                tokio::task::yield_now().await;
            }
            manager.cancel(&other).await.unwrap();
            assert!(manager.sessions.lock().await.active.is_some());
            let busy = manager
                .authorize_command(
                    &Uuid::new_v4().to_string(),
                    test_support::command("success"),
                    Duration::from_secs(3),
                    silent_sink(),
                )
                .await
                .unwrap_err();
            assert!(busy.to_string().contains("already in progress"));
            manager.cancel(&id).await.unwrap();
            assert!(pending
                .await
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("cancelled"));
            assert!(manager.sessions.lock().await.active.is_none());
            manager.cancel(&id).await.unwrap();
            let token = manager
                .authorize_command(
                    &Uuid::new_v4().to_string(),
                    test_support::command("success"),
                    Duration::from_secs(3),
                    silent_sink(),
                )
                .await
                .unwrap();
            assert!(token.contains("dummy-process-token"));
            manager.shutdown().await.unwrap();
        })
        .await
        .expect("authorization cancellation test timed out");
    }

    #[tokio::test]
    async fn shutdown_cancels_an_active_authorization() {
        timeout(Duration::from_secs(5), async {
            let manager = AuthorizationManager::default();
            let runner = manager.clone();
            let pending = tokio::spawn(async move {
                runner
                    .authorize_command(
                        &Uuid::new_v4().to_string(),
                        test_support::command("hang"),
                        Duration::from_secs(30),
                        silent_sink(),
                    )
                    .await
            });
            loop {
                if manager.sessions.lock().await.active.is_some() {
                    break;
                }
                tokio::task::yield_now().await;
            }
            manager.shutdown().await.unwrap();
            assert!(pending.await.unwrap().is_err());
            assert!(manager.sessions.lock().await.active.is_none());
        })
        .await
        .expect("authorization shutdown test timed out");
    }

    #[test]
    fn custom_client_credentials_require_both_parts() {
        assert!(OAuthClientCredentials::from_parts(None, None)
            .unwrap()
            .is_none());
        assert!(
            OAuthClientCredentials::from_parts(Some("  ".to_string()), Some("\t".to_string()))
                .unwrap()
                .is_none()
        );

        let credentials = OAuthClientCredentials::from_parts(
            Some(" client ".to_string()),
            Some(" secret ".to_string()),
        )
        .unwrap()
        .unwrap();
        assert_eq!(credentials.client_id, "client");
        assert_eq!(credentials.client_secret, "secret");

        for (id, secret) in [
            (Some("user-client-id".to_string()), None),
            (None, Some("user-client-secret".to_string())),
            (Some("user-client-id".to_string()), Some("  ".to_string())),
        ] {
            let error = OAuthClientCredentials::from_parts(id, secret)
                .err()
                .unwrap();
            assert!(error
                .to_string()
                .contains("both a client ID and a client secret"));
            assert!(!error.to_string().contains("user-client-id"));
            assert!(!error.to_string().contains("user-client-secret"));
        }
    }

    #[tokio::test]
    async fn credentials_reach_authorize_via_environment_and_replace_inherited_values() {
        timeout(Duration::from_secs(10), async {
            for (provider, id_key, secret_key) in [
                (
                    "drive",
                    "RCLONE_DRIVE_CLIENT_ID",
                    "RCLONE_DRIVE_CLIENT_SECRET",
                ),
                (
                    "dropbox",
                    "RCLONE_DROPBOX_CLIENT_ID",
                    "RCLONE_DROPBOX_CLIENT_SECRET",
                ),
            ] {
                let credentials = OAuthClientCredentials::from_parts(
                    Some("custom-client".to_string()),
                    Some("custom-secret".to_string()),
                )
                .unwrap();

                let (_keepalive, cancel) = watch::channel(false);
                let mut command = test_support::command("auth-env");
                command
                    .env(id_key, "inherited-client")
                    .env(secret_key, "inherited-secret");
                apply_client_credentials(&mut command, provider, credentials.as_ref()).unwrap();
                let outcome =
                    run_command(command, cancel, Duration::from_secs(3), silent_sink()).await;
                outcome.cleanup.unwrap();
                let token: serde_json::Value =
                    serde_json::from_str(&outcome.result.unwrap()).unwrap();
                assert_eq!(
                    token
                        .get(format!("{provider}_client_id"))
                        .and_then(serde_json::Value::as_str),
                    Some("custom-client")
                );
                assert_eq!(
                    token
                        .get(format!("{provider}_client_secret"))
                        .and_then(serde_json::Value::as_str),
                    Some("custom-secret")
                );

                // Empty form values must force rclone's built-in client even
                // when the parent environment carries custom credentials.
                let (_keepalive, cancel) = watch::channel(false);
                let mut command = test_support::command("auth-env");
                command
                    .env(id_key, "inherited-client")
                    .env(secret_key, "inherited-secret");
                apply_client_credentials(&mut command, provider, None).unwrap();
                let outcome =
                    run_command(command, cancel, Duration::from_secs(3), silent_sink()).await;
                outcome.cleanup.unwrap();
                let token: serde_json::Value =
                    serde_json::from_str(&outcome.result.unwrap()).unwrap();
                assert!(token
                    .get(&format!("{provider}_client_id"))
                    .unwrap()
                    .is_null());
                assert!(token
                    .get(&format!("{provider}_client_secret"))
                    .unwrap()
                    .is_null());
            }
        })
        .await
        .expect("authorization environment test timed out");
    }

    #[test]
    fn rejects_authorization_providers_without_a_known_env_mapping() {
        let error = client_env_keys("s3").err().unwrap();
        assert!(error
            .to_string()
            .contains("unsupported authorization provider"));
    }

    #[test]
    fn parses_actual_output_with_crlf_and_optional_fields() {
        let output =
            format!("Notice\r\n{BEGIN}\r\n{{\"access_token\":\"dummy-token\"}}\r\n{END}\r\n");
        let token: serde_json::Value =
            serde_json::from_str(&parse_token(output.as_bytes()).unwrap()).unwrap();
        assert_eq!(token["access_token"], "dummy-token");
    }

    #[test]
    fn rejects_invalid_or_ambiguous_payloads_without_echoing_them() {
        for payload in [
            "dummy-secret",
            "{}",
            "{\"access_token\":\"\"}",
            "{\"access_token\":1}",
        ] {
            let output = format!("{BEGIN}\n{payload}\n{END}");
            let error = parse_token(output.as_bytes()).unwrap_err();
            assert!(!format!("{error} {error:?}").contains("dummy-secret"));
        }
        assert!(parse_token(b"token = dummy-secret").is_err());
        assert!(parse_token(format!("{BEGIN}\n{{}}\n{END}\n{END}").as_bytes()).is_err());
        assert!(parse_token(format!("{END}\n{BEGIN}").as_bytes()).is_err());
    }

    #[test]
    fn parses_the_consent_url_from_rclone_notices() {
        assert_eq!(
            parse_auth_url(
                "2026/11/23 10:00:00 NOTICE: Please go to the following link: \
                 http://127.0.0.1:53682/auth?state=abc\r",
            ),
            Some("http://127.0.0.1:53682/auth?state=abc".to_string())
        );
        assert_eq!(
            parse_auth_url(
                "NOTICE: If your browser doesn't open automatically go to the following link: \
                 127.0.0.1:53682/auth?state=abc",
            ),
            Some("http://127.0.0.1:53682/auth?state=abc".to_string())
        );
        assert_eq!(
            parse_auth_url(
                "NOTICE: Please go to the following link: \u{1b}[0m\
                 http://127.0.0.1:53682/auth?state=abc\u{1b}[0m",
            ),
            Some("http://127.0.0.1:53682/auth?state=abc".to_string())
        );
        assert_eq!(
            parse_auth_url(
                "NOTICE: Please go to the following link: https://example.com/auth?state=abc",
            ),
            None
        );
        assert_eq!(parse_auth_url("NOTICE: Waiting for code..."), None);
    }

    #[tokio::test]
    async fn reports_the_browser_link_while_waiting_for_the_token() {
        timeout(Duration::from_secs(5), async {
            let (_keepalive, cancel) = watch::channel(false);
            let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let collected = seen.clone();
            let sink: AuthUrlSink = Arc::new(move |url: &str| {
                collected.lock().unwrap().push(url.to_string());
            });
            let outcome = run_command(
                test_support::command("url"),
                cancel,
                Duration::from_secs(3),
                sink,
            )
            .await;
            outcome.cleanup.unwrap();
            let token: serde_json::Value = serde_json::from_str(&outcome.result.unwrap()).unwrap();
            assert_eq!(token["access_token"], "dummy-process-token");
            assert_eq!(
                seen.lock().unwrap().clone(),
                vec!["http://127.0.0.1:53682/auth?state=test-state".to_string()]
            );
        })
        .await
        .expect("authorization URL test timed out");
    }

    #[tokio::test]
    async fn output_limit_is_enforced() {
        assert!(read_output(&vec![b'x'; MAX_OUTPUT + 1][..]).await.is_err());
    }

    #[tokio::test]
    async fn early_cancellation_and_shutdown_reject_new_sessions() {
        let manager = AuthorizationManager::default();
        let id = Uuid::new_v4().to_string();
        manager.cancel(&id).await.unwrap();
        let error = manager
            .authorize_command(
                &id,
                Command::new("unused-test-command"),
                Duration::from_secs(1),
                silent_sink(),
            )
            .await
            .unwrap_err();
        assert!(error.to_string().contains("cancelled"));
        manager.shutdown().await.unwrap();
        assert!(manager
            .authorize_command(
                &Uuid::new_v4().to_string(),
                Command::new("unused-test-command"),
                Duration::from_secs(1),
                silent_sink(),
            )
            .await
            .is_err());
    }
}
