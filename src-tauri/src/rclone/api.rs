use serde_json::{json, Value};
use std::sync::Arc;

use crate::error::AppError;

#[derive(Debug, Clone, Default)]
pub struct SyncRunOptions {
    pub dry_run: bool,
    pub allow_deletes: bool,
    pub bandwidth: String,
    pub excludes: Vec<String>,
    pub group: String,
}

#[derive(Clone)]
pub struct RcloneApi {
    base_url: String,
    user: String,
    pass: String,
    http: Arc<reqwest::Client>,
}

impl RcloneApi {
    pub fn new(port: u16, user: &str, pass: &str) -> Self {
        RcloneApi {
            base_url: format!("http://127.0.0.1:{}", port),
            user: user.to_string(),
            pass: pass.to_string(),
            http: Arc::new(
                reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(30))
                    .build()
                    .unwrap_or_else(|_| reqwest::Client::new()),
            ),
        }
    }

    #[cfg(test)]
    pub fn with_client(port: u16, user: &str, pass: &str, client: Arc<reqwest::Client>) -> Self {
        RcloneApi {
            base_url: format!("http://127.0.0.1:{}", port),
            user: user.to_string(),
            pass: pass.to_string(),
            http: client,
        }
    }

    #[cfg(test)]
    pub fn client(&self) -> Arc<reqwest::Client> {
        self.http.clone()
    }
    fn endpoint_url(&self, endpoint: &str) -> String {
        format!("{}/{}", self.base_url, endpoint.trim_start_matches('/'))
    }

    pub async fn call(&self, endpoint: &str, payload: Option<Value>) -> Result<Value, AppError> {
        let endpoint = trusted_endpoint(endpoint)?;
        let url = self.endpoint_url(endpoint);
        let response = self
            .http
            .post(url)
            .basic_auth(&self.user, Some(&self.pass))
            .json(&payload.unwrap_or_else(|| json!({})))
            .send()
            .await?;

        let status = response.status();
        if !status.is_success() {
            return Err(rc_failure(endpoint, status));
        }
        let text = response.text().await?;
        parse_response(&text)
    }

    pub async fn version(&self) -> Result<Value, AppError> {
        self.call("core/version", None).await
    }

    pub async fn obscure(&self, clear: &str) -> Result<String, AppError> {
        let v = self
            .call("core/obscure", Some(json!({ "clear": clear })))
            .await?;
        parse_obscured(&v)
    }

    pub async fn list_remotes(&self) -> Result<Value, AppError> {
        self.call("config/dump", None).await
    }

    pub async fn create_remote(
        &self,
        name: &str,
        remote_type: &str,
        parameters: Value,
    ) -> Result<Value, AppError> {
        self.call(
            "config/create",
            Some(json!({
                "name": name,
                "type": remote_type,
                "parameters": parameters,
            })),
        )
        .await
    }

    pub async fn delete_remote(&self, name: &str) -> Result<Value, AppError> {
        self.call("config/delete", Some(json!({ "name": name })))
            .await
    }

    pub async fn list_dir(&self, fs: &str, remote: &str) -> Result<Value, AppError> {
        self.call(
            "operations/list",
            Some(json!({
                "fs": fs,
                "remote": remote,
                "opt": {
                    "recursive": false,
                    "showHashes": false,
                    "metadata": false
                }
            })),
        )
        .await
    }

    pub async fn start_sync(
        &self,
        direction: &str,
        source: &str,
        destination: &str,
        options: &SyncRunOptions,
    ) -> Result<Value, AppError> {
        let endpoint = format!("sync/{}", direction);
        self.call(
            &endpoint,
            Some(sync_payload(direction, source, destination, options)),
        )
        .await
    }

    pub async fn job_status(&self, job_id: u64) -> Result<Value, AppError> {
        self.call("job/status", Some(json!({ "jobid": job_id })))
            .await
    }

    pub async fn stop_job(&self, job_id: u64) -> Result<Value, AppError> {
        self.call("job/stop", Some(json!({ "jobid": job_id })))
            .await
    }

    pub async fn stats(&self, group: Option<&str>) -> Result<Value, AppError> {
        self.call("core/stats", Some(stats_payload(group))).await
    }

    /// Completed transfers for a stats group, including failed ones.
    pub async fn transferred(&self, group: Option<&str>) -> Result<Value, AppError> {
        self.call("core/transferred", Some(stats_payload(group)))
            .await
    }
}

/// A single failed transfer reported by `core/transferred`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferFailure {
    pub name: String,
    pub error: String,
    /// Millisecond unix epoch, when rclone reported one.
    pub timestamp_ms: Option<u64>,
}

/// Extracts failed transfers from a `core/transferred` response. The endpoint
/// returns completed transfers of all kinds; only entries carrying a non-empty
/// `error` describe a failure.
pub fn parse_transferred(value: &Value) -> Vec<TransferFailure> {
    let mut failures = Vec::new();
    let Some(entries) = value.get("transferred").and_then(Value::as_array) else {
        return failures;
    };
    for entry in entries {
        let error = entry
            .get("error")
            .and_then(Value::as_str)
            .filter(|error| !error.trim().is_empty())
            .map(str::trim);
        let Some(error) = error else { continue };
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        failures.push(TransferFailure {
            name,
            error: error.to_string(),
            timestamp_ms: entry.get("timestamp").and_then(Value::as_u64),
        });
    }
    failures
}

fn sync_payload(
    direction: &str,
    source: &str,
    destination: &str,
    options: &SyncRunOptions,
) -> Value {
    let mut config = serde_json::Map::new();
    if options.dry_run {
        config.insert("DryRun".to_string(), json!(true));
    }
    if !options.bandwidth.trim().is_empty() {
        config.insert("BWLimit".to_string(), json!(options.bandwidth.trim()));
    }
    // `--max-delete 0` makes rclone abort if it would have to delete anything.
    // `copy` and `move` do not clean the destination, so the guard is sync-only.
    if direction == "sync" && !options.allow_deletes {
        config.insert("MaxDelete".to_string(), json!(0));
    }

    let mut payload = json!({
        "srcFs": source,
        "dstFs": destination,
        "_async": true,
    });

    if !config.is_empty() {
        payload["_config"] = Value::Object(config);
    }
    if !options.excludes.is_empty() {
        payload["_filter"] = json!({ "ExcludeRule": options.excludes });
    }
    if !options.group.trim().is_empty() {
        payload["_group"] = json!(options.group.trim());
    }

    payload
}

fn stats_payload(group: Option<&str>) -> Value {
    match group.map(str::trim).filter(|group| !group.is_empty()) {
        Some(group) => json!({ "group": group }),
        None => json!({}),
    }
}

fn parse_response(text: &str) -> Result<Value, AppError> {
    let value: Value = serde_json::from_str(text)
        .map_err(|_| AppError::Rclone("invalid RC response".to_string()))?;
    if !value.is_object() {
        return Err(AppError::Rclone("invalid RC response".to_string()));
    }
    Ok(value)
}

fn parse_obscured(value: &Value) -> Result<String, AppError> {
    value
        .get("obscured")
        .and_then(|value| value.as_str())
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| AppError::Rclone("invalid obscure response".to_string()))
}

fn trusted_endpoint(endpoint: &str) -> Result<&'static str, AppError> {
    match endpoint.trim_start_matches('/') {
        "core/version" => Ok("core/version"),
        "core/obscure" => Ok("core/obscure"),
        "config/dump" => Ok("config/dump"),
        "config/create" => Ok("config/create"),
        "config/delete" => Ok("config/delete"),
        "operations/list" => Ok("operations/list"),
        "sync/sync" => Ok("sync/sync"),
        "sync/copy" => Ok("sync/copy"),
        "sync/move" => Ok("sync/move"),
        "job/status" => Ok("job/status"),
        "job/stop" => Ok("job/stop"),
        "core/stats" => Ok("core/stats"),
        "core/transferred" => Ok("core/transferred"),
        _ => Err(AppError::Rclone("unsupported RC operation".to_string())),
    }
}

fn rc_failure(endpoint: &'static str, status: reqwest::StatusCode) -> AppError {
    let category = match status.as_u16() {
        401 | 403 => "authorization denied",
        400 | 422 => "invalid request",
        404 => "resource unavailable",
        408 | 504 => "request timed out",
        _ => "remote operation failed",
    };
    AppError::Rclone(format!(
        "RC {endpoint}: HTTP {} ({category})",
        status.as_u16()
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    async fn receive_request(stream: &mut tokio::net::TcpStream) -> Vec<u8> {
        use tokio::io::AsyncReadExt;

        let mut request = Vec::new();
        let mut buffer = [0; 1024];
        let header_end = loop {
            let count = stream.read(&mut buffer).await.unwrap();
            assert!(count > 0, "connection closed before request headers");
            request.extend_from_slice(&buffer[..count]);
            if let Some(end) = request.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                break end + 4;
            }
        };
        let headers = String::from_utf8_lossy(&request[..header_end]);
        let content_length: usize = headers
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
            .map(|(_, value)| value.trim().parse().unwrap())
            .unwrap_or(0);
        while request.len() < header_end + content_length {
            let count = stream.read(&mut buffer).await.unwrap();
            assert!(count > 0, "connection closed before request body");
            request.extend_from_slice(&buffer[..count]);
        }
        request
    }
    #[test]
    fn errors_do_not_reflect_untrusted_endpoints() {
        let error =
            trusted_endpoint("https://dummy-user:dummy-secret@example.invalid").unwrap_err();
        assert!(!format!("{error:?}").contains("dummy-secret"));
        let error = rc_failure("config/create", reqwest::StatusCode::BAD_REQUEST);
        assert_eq!(
            error.to_string(),
            "rclone error: RC config/create: HTTP 400 (invalid request)"
        );
    }

    #[tokio::test]
    async fn rc_error_body_is_not_returned_to_ipc() {
        use tokio::io::AsyncWriteExt;
        use tokio::net::TcpListener;
        use tokio::time::{timeout, Duration};

        timeout(Duration::from_secs(5), async {
            let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let api = RcloneApi::new(listener.local_addr().unwrap().port(), "user", "pass");
            let server = async {
                let (mut stream, _) = listener.accept().await.unwrap();
                let request = receive_request(&mut stream).await;
                assert!(request.starts_with(b"POST /config/create HTTP/1.1\r\n"));
                let body = r#"{"error":"dummy-secret","input":{"token":"dummy-token","nested":{"password":"dummy-password"}}}"#;
                let response = format!(
                    "HTTP/1.1 400 Bad Request\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(), body
                );
                let _ = stream.write_all(response.as_bytes()).await;
            };
            let request = async {
                let error = api.create_remote("test", "local", json!({})).await.unwrap_err();
                let diagnostic = format!("{error} {error:?} {}", serde_json::to_string(&error).unwrap());
                for secret in ["dummy-secret", "dummy-token", "dummy-password", "input"] {
                    assert!(!diagnostic.contains(secret));
                }
                assert!(diagnostic.contains("HTTP 400"));
            };
            tokio::join!(server, request);
        })
        .await
        .expect("RC failure test timed out");
    }

    #[test]
    fn test_rclone_api_new_creates_correct_base_url() {
        let api = RcloneApi::new(5572, "user", "pass");
        assert_eq!(api.base_url, "http://127.0.0.1:5572");
        assert_eq!(api.user, "user");
        assert_eq!(api.pass, "pass");
    }

    #[test]
    fn test_endpoint_urls_have_a_single_path_separator() {
        let api = RcloneApi::new(5572, "user", "pass");
        let shared_api = RcloneApi::with_client(5572, "user", "pass", api.client());
        for client in [&api, &shared_api] {
            for endpoint in [
                "core/version",
                "core/obscure",
                "config/dump",
                "config/create",
                "config/delete",
                "operations/list",
                "sync/copy",
                "job/status",
                "job/stop",
                "core/stats",
                "core/transferred",
            ] {
                let expected = format!("http://127.0.0.1:5572/{endpoint}");
                assert_eq!(client.endpoint_url(endpoint), expected);
                assert_eq!(client.endpoint_url(&format!("/{endpoint}")), expected);
            }
        }
    }

    #[tokio::test]
    async fn test_version_request_reaches_rc_path() {
        use tokio::io::AsyncWriteExt;
        use tokio::net::TcpListener;
        use tokio::time::{timeout, Duration};

        timeout(Duration::from_secs(5), async {
            let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let api = RcloneApi::new(port, "user", "pass");
            let shared_api = RcloneApi::with_client(port, "user", "pass", api.client());
            let server = async {
                for _ in 0..2 {
                    let (mut stream, _) = listener.accept().await.unwrap();
                    let request = receive_request(&mut stream).await;
                    assert!(request.starts_with(b"POST /core/version HTTP/1.1\r\n"));
                    let body = r#"{"version":"v-test"}"#;
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    stream.write_all(response.as_bytes()).await.unwrap();
                }
            };
            let requests = async {
                for client in [&api, &shared_api] {
                    let response = client.version().await.unwrap();
                    assert_eq!(response["version"], "v-test");
                }
            };
            tokio::join!(server, requests);
        })
        .await
        .expect("RC request test timed out");
    }

    #[test]
    fn test_obscure_response_parsing() {
        let response = json!({ "obscured": "encrypted_password" });
        let obscured = parse_obscured(&response).unwrap();
        assert_eq!(obscured, "encrypted_password");
    }

    #[test]
    fn test_obscure_response_missing_field() {
        let response = json!({});
        assert!(parse_obscured(&response).is_err());
        assert!(parse_obscured(&json!({ "obscured": "" })).is_err());
        let error = parse_response("dummy-secret invalid JSON").unwrap_err();
        assert!(!format!("{error:?}").contains("dummy-secret"));
        assert!(parse_response("[]").is_err());
    }

    #[test]
    fn test_version_response_parsing() {
        let response = json!({
            "version": "v1.67.0",
            "os": "linux",
            "arch": "amd64",
            "osVersion": "6.8.0"
        });
        let version = response
            .get("version")
            .and_then(|x| x.as_str())
            .unwrap_or("");
        let os = response.get("os").and_then(|x| x.as_str()).unwrap_or("");
        let arch = response.get("arch").and_then(|x| x.as_str()).unwrap_or("");
        let os_version = response
            .get("osVersion")
            .and_then(|x| x.as_str())
            .unwrap_or("");
        assert_eq!(version, "v1.67.0");
        assert_eq!(os, "linux");
        assert_eq!(arch, "amd64");
        assert_eq!(os_version, "6.8.0");
    }

    #[test]
    fn sync_payload_includes_run_options() {
        let options = SyncRunOptions {
            dry_run: true,
            allow_deletes: false,
            bandwidth: "10M".to_string(),
            excludes: vec![".git/**".to_string(), "node_modules/**".to_string()],
            group: "run-1".to_string(),
        };
        let payload = sync_payload("sync", "local:/src", "gdrive:/dst", &options);

        assert_eq!(payload["_async"], true);
        assert_eq!(payload["_config"]["DryRun"], true);
        assert_eq!(payload["_config"]["BWLimit"], "10M");
        assert_eq!(payload["_config"]["MaxDelete"], 0);
        assert_eq!(payload["_filter"]["ExcludeRule"][0], ".git/**");
        assert_eq!(payload["_group"], "run-1");
    }

    #[test]
    fn copy_payload_does_not_limit_deletes() {
        let options = SyncRunOptions {
            allow_deletes: false,
            ..SyncRunOptions::default()
        };
        let payload = sync_payload("copy", "a:", "b:", &options);
        assert!(payload.get("_config").is_none());
        assert!(payload.get("_filter").is_none());
        assert!(payload.get("_group").is_none());
    }

    #[test]
    fn stats_payload_scopes_the_group() {
        assert_eq!(stats_payload(Some("job/7"))["group"], "job/7");
        assert_eq!(stats_payload(None), json!({}));
        assert_eq!(stats_payload(Some("  ")), json!({}));
    }

    #[test]
    fn test_list_remotes_response_parsing() {
        let response = json!({
            "remote1": { "type": "local" },
            "remote2": { "type": "drive" }
        });
        let obj = response.as_object().unwrap();
        let mut names: Vec<String> = obj.keys().cloned().collect();
        names.sort();
        assert_eq!(names, vec!["remote1", "remote2"]);
    }

    #[test]
    fn parse_transferred_extracts_only_failures() {
        let response = json!({
            "transferred": [
                { "name": "ok.txt", "bytes": 100, "error": "" },
                { "name": "bad one.txt", "bytes": 0, "error": "corrupted on transfer", "timestamp": 1730000000123_u64 },
                { "name": "also bad.txt", "error": "  connection refused  " },
                { "name": "deleted.txt", "error": null }
            ]
        });
        let failures = parse_transferred(&response);
        assert_eq!(failures.len(), 2);
        assert_eq!(failures[0].name, "bad one.txt");
        assert_eq!(failures[0].error, "corrupted on transfer");
        assert_eq!(failures[0].timestamp_ms, Some(1730000000123));
        assert_eq!(failures[1].name, "also bad.txt");
        assert_eq!(failures[1].error, "connection refused");
        assert_eq!(failures[1].timestamp_ms, None);
    }

    #[test]
    fn parse_transferred_ignores_malformed_and_empty_responses() {
        assert!(parse_transferred(&json!({})).is_empty());
        assert!(parse_transferred(&json!({ "transferred": "nope" })).is_empty());
        assert!(parse_transferred(&json!({ "transferred": [{ "error": 5 }] })).is_empty());
    }
}
