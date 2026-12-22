use serde::Serialize;
use tauri::Emitter;

use crate::error::AppError;
use crate::model::remote::RemoteSummary;
use crate::rclone::authorize;
use crate::rclone::supervisor::Supervisor;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteAuthorizeResult {
    pub token: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AuthUrlEvent {
    request_id: String,
    url: String,
}

/// Sentinel keys / key suffixes whose values must be obscured before
/// `config/create`. OAuth token fields must never appear here — rclone stores
/// tokens as plain JSON. OAuth client secrets are also stored in plain text by
/// rclone and passed verbatim to the token endpoint, so they must not be
/// obscured either.
fn needs_obscuring(key: &str) -> bool {
    if key == "client_secret" {
        return false;
    }
    key.ends_with("_secret")
        || key == "pass"
        || key == "password"
        || key == "secret_access_key"
        || key == "secret_access_token"
}

/// `config/create` runs rclone's interactive config state machine with
/// auto-confirm. When a `token` is already supplied it still asks "Token
/// already configured - replace it?" and takes the default (Yes), which
/// re-opens the browser for a fresh OAuth flow and discards the token captured
/// by `rclone authorize`. Answering that question with `false` makes rclone keep
/// the supplied token instead of re-authorizing. `config_*` keys are ephemeral,
/// so this is not persisted to the config file.
fn keep_supplied_token(params: &mut serde_json::Value) {
    let Some(obj) = params.as_object_mut() else {
        return;
    };
    let has_token = obj
        .get("token")
        .and_then(|v| v.as_str())
        .is_some_and(|token| !token.trim().is_empty());
    if has_token {
        obj.insert(
            "config_refresh_token".to_string(),
            serde_json::Value::String("false".to_string()),
        );
    }
}

fn validate_name(name: &str) -> Result<(), AppError> {
    let mut chars = name.chars();
    let first = chars
        .next()
        .ok_or_else(|| AppError::Rclone("remote name is required".to_string()))?;
    if !first.is_ascii_lowercase() {
        return Err(AppError::Rclone(
            "remote name must start with a lowercase letter".to_string(),
        ));
    }
    for c in chars {
        if !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-') {
            return Err(AppError::Rclone(
                "remote name may only contain lowercase letters, digits, '_' or '-'".to_string(),
            ));
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn list_remotes(
    sidecar: tauri::State<'_, Supervisor>,
) -> Result<Vec<RemoteSummary>, AppError> {
    let api = sidecar.ensure_api().await?;
    let dump = api.list_remotes().await?;
    let mut out = Vec::new();
    if let Some(obj) = dump.as_object() {
        for name in obj.keys() {
            let remote_type = dump
                .get(name)
                .and_then(|v| v.get("type"))
                .and_then(|x| x.as_str())
                .unwrap_or("unknown")
                .to_string();
            out.push(RemoteSummary {
                name: name.clone(),
                remote_type,
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

#[tauri::command]
pub async fn create_remote(
    sidecar: tauri::State<'_, Supervisor>,
    name: String,
    remote_type: String,
    parameters: serde_json::Value,
) -> Result<RemoteSummary, AppError> {
    validate_name(&name)?;
    let api = sidecar.ensure_api().await?;

    // Check for case-insensitive duplicate
    let dump = api.list_remotes().await?;
    if let Some(obj) = dump.as_object() {
        for existing_name in obj.keys() {
            if existing_name.eq_ignore_ascii_case(&name) {
                return Err(AppError::Rclone(format!(
                    "remote '{}' already exists (case-insensitive)",
                    existing_name
                )));
            }
        }
    }

    let mut params = parameters.clone();
    if let Some(obj) = params.as_object_mut() {
        for (k, v) in obj.clone() {
            if needs_obscuring(&k) {
                if let Some(s) = v.as_str() {
                    let obscured = api.obscure(s).await?;
                    obj.insert(k, serde_json::Value::String(obscured));
                }
            }
        }
    }

    // Keep the token captured by `rclone authorize` instead of letting
    // config/create auto-confirm a fresh browser OAuth flow.
    keep_supplied_token(&mut params);

    api.create_remote(&name, &remote_type, params).await?;
    Ok(RemoteSummary { name, remote_type })
}

#[tauri::command]
pub async fn delete_remote(
    sidecar: tauri::State<'_, Supervisor>,
    name: String,
) -> Result<(), AppError> {
    let api = sidecar.ensure_api().await?;
    api.delete_remote(&name).await?;
    Ok(())
}

#[tauri::command]
pub async fn test_remote(
    sidecar: tauri::State<'_, Supervisor>,
    name: String,
) -> Result<bool, AppError> {
    let api = sidecar.ensure_api().await?;
    match api.list_dir(&format!("{}:", name), "").await {
        Ok(_) => Ok(true),
        Err(_) => Ok(false),
    }
}

#[tauri::command]
pub async fn remote_authorize(
    app: tauri::AppHandle,
    authorizations: tauri::State<'_, authorize::AuthorizationManager>,
    provider: String,
    request_id: String,
    client_id: Option<String>,
    client_secret: Option<String>,
) -> Result<RemoteAuthorizeResult, AppError> {
    let event_request_id = request_id.clone();
    let sink: authorize::AuthUrlSink = std::sync::Arc::new(move |url: &str| {
        let _ = app.emit(
            "remote:auth-url",
            AuthUrlEvent {
                request_id: event_request_id.clone(),
                url: url.to_string(),
            },
        );
        // Best effort: the UI always shows the link, so a failed opener is not
        // fatal. Opening off the async runtime keeps the token read responsive.
        let url = url.to_string();
        drop(tauri::async_runtime::spawn_blocking(move || {
            let _ = crate::opener::open_url(&url);
        }));
    });
    let token = authorizations
        .authorize(&provider, client_id, client_secret, &request_id, sink)
        .await?;
    Ok(RemoteAuthorizeResult { token })
}

#[tauri::command]
pub async fn open_external_url(url: String) -> Result<(), AppError> {
    let url = crate::opener::validate_auth_url(&url)?;
    tauri::async_runtime::spawn_blocking(move || crate::opener::open_url(&url))
        .await
        .map_err(|_| AppError::Other("browser opener task failed".to_string()))?
}

#[tauri::command]
pub async fn cancel_remote_authorize(
    authorizations: tauri::State<'_, authorize::AuthorizationManager>,
    request_id: String,
) -> Result<(), AppError> {
    authorizations.cancel(&request_id).await
}

#[cfg(test)]
mod needs_obscuring_tests {
    use super::needs_obscuring;

    #[test]
    fn obscures_secret_suffixed_and_password_keys() {
        assert!(needs_obscuring("pass"));
        assert!(needs_obscuring("password"));
        assert!(needs_obscuring("some_secret"));
    }

    #[test]
    fn obscures_s3_secret_key_fields() {
        assert!(needs_obscuring("secret_access_key"));
        assert!(needs_obscuring("secret_access_token"));
    }

    #[test]
    fn does_not_obscure_tokens_or_plain_fields() {
        // OAuth tokens are stored plain by rclone and must never be obscured.
        assert!(!needs_obscuring("token"));
        assert!(!needs_obscuring("refresh_token"));
        // rclone stores OAuth client secrets in plain text and passes them
        // verbatim to the token endpoint, so obscuring them breaks refresh.
        assert!(!needs_obscuring("client_secret"));
        // Non-secret configuration.
        assert!(!needs_obscuring("client_id"));
        assert!(!needs_obscuring("region"));
        assert!(!needs_obscuring("key_file"));
        assert!(!needs_obscuring("access_key_id"));
    }
}

#[cfg(test)]
mod keep_supplied_token_tests {
    use super::keep_supplied_token;
    use serde_json::json;

    #[test]
    fn keeps_a_supplied_token() {
        let mut params = json!({ "token": "{\"access_token\":\"abc\"}" });
        keep_supplied_token(&mut params);
        assert_eq!(params["config_refresh_token"], "false");
        // The token itself must be left untouched.
        assert_eq!(params["token"], "{\"access_token\":\"abc\"}");
    }

    #[test]
    fn overrides_an_existing_refresh_answer() {
        let mut params = json!({ "token": "abc", "config_refresh_token": "true" });
        keep_supplied_token(&mut params);
        assert_eq!(params["config_refresh_token"], "false");
    }

    #[test]
    fn does_nothing_without_a_usable_token() {
        for mut params in [
            json!({}),
            json!({ "client_id": "x" }),
            json!({ "token": "" }),
            json!({ "token": "   " }),
            json!({ "token": 42 }),
            json!({ "token": null }),
        ] {
            keep_supplied_token(&mut params);
            assert!(params.get("config_refresh_token").is_none());
        }
    }

    #[test]
    fn tolerates_non_object_parameters() {
        for mut params in [json!(null), json!("text"), json!([]), json!(7)] {
            keep_supplied_token(&mut params);
            assert!(params.get("config_refresh_token").is_none());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::remote::RemoteSummary;

    #[test]
    fn test_validate_name_empty() {
        assert!(validate_name("").is_err());
    }

    #[test]
    fn test_validate_name_starts_with_lowercase() {
        assert!(validate_name("valid").is_ok());
        assert!(validate_name("Valid").is_err());
        assert!(validate_name("1invalid").is_err());
        assert!(validate_name("-invalid").is_err());
        assert!(validate_name("_invalid").is_err());
    }

    #[test]
    fn test_validate_name_allowed_chars() {
        assert!(validate_name("valid_name").is_ok());
        assert!(validate_name("valid-name").is_ok());
        assert!(validate_name("valid123").is_ok());
        assert!(validate_name("v").is_ok());
    }

    #[test]
    fn test_validate_name_disallowed_chars() {
        assert!(validate_name("invalid.name").is_err());
        assert!(validate_name("invalid@name").is_err());
        assert!(validate_name("invalid name").is_err());
        assert!(validate_name("INVALID").is_err());
        assert!(validate_name("Invalid_Name").is_err());
    }

    #[test]
    fn test_remote_summary_serialization() {
        let summary = RemoteSummary {
            name: "myremote".to_string(),
            remote_type: "drive".to_string(),
        };
        let json = serde_json::to_value(&summary).unwrap();
        assert_eq!(json["name"], "myremote");
        assert_eq!(json["remoteType"], "drive");
    }

    #[test]
    fn test_remote_authorize_result_serialization() {
        let result = RemoteAuthorizeResult {
            token: "abc123".to_string(),
        };
        let json = serde_json::to_value(&result).unwrap();
        assert_eq!(json["token"], "abc123");
    }

    #[test]
    fn test_case_insensitive_duplicate_detection() {
        let existing_names = vec!["myremote", "MyRemote", "MYREMOTE"];
        for existing in existing_names {
            assert!(existing.eq_ignore_ascii_case("myremote"));
            assert!(existing.eq_ignore_ascii_case("MYREMOTE"));
            assert!(existing.eq_ignore_ascii_case("MyRemote"));
        }
        assert!("other".eq_ignore_ascii_case("other"));
        assert!("Other".eq_ignore_ascii_case("other"));
    }
}
