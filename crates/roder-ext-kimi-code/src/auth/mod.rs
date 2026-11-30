mod device;
mod store;

use std::time::{Duration, Instant};

use reqwest::Url;
use roder_http_kit::shared_http_client;
use serde::Deserialize;

use crate::browser::open_browser;
use device::{RODER_VERSION, device_header_map};
use store::{default_token_type, normalize, now_millis};

pub use device::inference_headers;
pub use store::{Store, Tokens};

const DEFAULT_OAUTH_HOST: &str = "https://auth.kimi.com";
pub const DEFAULT_MANAGED_BASE_URL: &str = "https://api.kimi.com/coding/v1";
pub const DEFAULT_OPEN_PLATFORM_BASE_URL: &str = "https://api.moonshot.ai/v1";
const CLIENT_ID: &str = "17e5f671-d194-4dfb-9706-5516cb48c098";
const REFRESH_EXPIRY_SKEW_MILLIS: i64 = 3 * 60 * 1000;

fn auth_user_agent() -> String {
    format!("Roder/{RODER_VERSION} (+https://roder.sh)")
}

#[derive(Debug, Default, Deserialize)]
struct TokenResponse {
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    refresh_token: String,
    #[serde(default)]
    expires_in: i64,
    #[serde(default)]
    token_type: String,
    #[serde(default)]
    scope: String,
}

#[derive(Debug, Default, Deserialize)]
struct DeviceAuthorizationResponse {
    device_code: String,
    user_code: String,
    verification_uri: String,
    verification_uri_complete: Option<String>,
    expires_in: u64,
    interval: u64,
}

#[derive(Debug, Default, Deserialize)]
struct DeviceTokenErrorResponse {
    error: String,
    error_description: Option<String>,
}

pub fn managed_base_url() -> String {
    std::env::var("KIMI_CODE_BASE_URL")
        .ok()
        .or_else(|| std::env::var("RODER_KIMI_CODE_BASE_URL").ok())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_MANAGED_BASE_URL.to_string())
}

pub fn oauth_host() -> String {
    std::env::var("KIMI_CODE_OAUTH_HOST")
        .ok()
        .or_else(|| std::env::var("KIMI_OAUTH_HOST").ok())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_OAUTH_HOST.to_string())
}

pub fn has_stored_tokens() -> bool {
    Store::new()
        .load()
        .ok()
        .is_some_and(|tokens| !tokens.refresh.trim().is_empty() || !tokens.access.trim().is_empty())
}

pub async fn access_token() -> anyhow::Result<Option<String>> {
    let store = Store::new();
    let tokens = store.load()?;
    if tokens.refresh.trim().is_empty() && tokens.access.trim().is_empty() {
        return Ok(None);
    }
    let now = now_millis();
    if !tokens.access.trim().is_empty() && tokens.expires > now + REFRESH_EXPIRY_SKEW_MILLIS {
        return Ok(Some(tokens.access));
    }
    if tokens.refresh.trim().is_empty() {
        return Ok(None);
    }
    let mut refreshed = refresh(&tokens.refresh).await?;
    if refreshed.refresh.is_empty() {
        refreshed.refresh = tokens.refresh;
    }
    if refreshed.scope.is_empty() {
        refreshed.scope = tokens.scope;
    }
    let access = refreshed.access.clone();
    store.save(refreshed)?;
    Ok(Some(access))
}

pub async fn device_flow() -> anyhow::Result<Tokens> {
    let oauth_host = oauth_host();
    let device_endpoint = device_authorization_url(&oauth_host)?;
    let token_endpoint = token_url(&oauth_host)?;

    let response = shared_http_client()
        .post(device_endpoint)
        .header(reqwest::header::USER_AGENT, auth_user_agent())
        .headers(device_header_map()?)
        .form(&[("client_id", CLIENT_ID)])
        .send()
        .await?;
    let status = response.status();
    let text = response.text().await?;
    if !status.is_success() {
        anyhow::bail!(
            "kimi-code device authorization request failed: {status} {}",
            text.trim()
        );
    }
    let device_auth: DeviceAuthorizationResponse = serde_json::from_str(&text).map_err(|e| {
        anyhow::anyhow!("kimi-code device authorization response was not valid JSON: {e}\n{text}")
    })?;

    let verification_uri = device_auth
        .verification_uri_complete
        .as_ref()
        .unwrap_or(&device_auth.verification_uri);
    eprintln!("Kimi Code device sign-in");
    eprintln!("User code: {}", device_auth.user_code);
    eprintln!("Open: {verification_uri}");
    open_browser(verification_uri).or_else(|err| {
        eprintln!("Could not open browser automatically: {err}");
        Ok::<(), anyhow::Error>(())
    })?;

    let token = poll_device_token(
        &token_endpoint,
        &device_auth.device_code,
        device_auth.interval,
        device_auth.expires_in,
    )
    .await?;
    Store::new().save(token.clone())?;
    Ok(token)
}

async fn poll_device_token(
    token_endpoint: &str,
    device_code: &str,
    mut interval: u64,
    expires_in: u64,
) -> anyhow::Result<Tokens> {
    let max_interval = 60;
    if interval == 0 {
        interval = 5;
    }
    let expires_at = Instant::now() + Duration::from_secs(expires_in);
    let client = shared_http_client();
    let user_agent = auth_user_agent();
    loop {
        if Instant::now() >= expires_at {
            anyhow::bail!("kimi-code device sign-in expired");
        }
        let response = client
            .post(token_endpoint)
            .header(reqwest::header::USER_AGENT, &user_agent)
            .headers(device_header_map()?)
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("device_code", device_code),
                ("client_id", CLIENT_ID),
            ])
            .send()
            .await?;
        let status = response.status();
        let text = response.text().await?;
        if status.is_success() {
            let token_response = parse_token_response(&text)?;
            return tokens_from_response(token_response);
        }
        let error: DeviceTokenErrorResponse = match serde_json::from_str(&text) {
            Ok(error) => error,
            Err(_) => {
                anyhow::bail!(
                    "kimi-code device token request failed: {status} {}",
                    text.trim()
                );
            }
        };
        match error.error.as_str() {
            "authorization_pending" => tokio::time::sleep(Duration::from_secs(interval)).await,
            "slow_down" => {
                interval = (interval + 5).min(max_interval);
                tokio::time::sleep(Duration::from_secs(interval)).await;
            }
            "expired_token" => anyhow::bail!("kimi-code device sign-in expired (expired_token)"),
            "access_denied" => {
                let desc = error
                    .error_description
                    .as_deref()
                    .unwrap_or("access denied");
                anyhow::bail!("kimi-code device sign-in denied: {desc}");
            }
            other => {
                let desc = error.error_description.as_deref().unwrap_or(other);
                anyhow::bail!("kimi-code device sign-in error: {desc}");
            }
        }
    }
}

pub async fn status() -> anyhow::Result<Option<Tokens>> {
    let tokens = Store::new().load()?;
    Ok((!tokens.refresh.trim().is_empty()).then_some(tokens))
}

pub fn logout() -> anyhow::Result<()> {
    Store::new().delete()
}

async fn refresh(refresh_token: &str) -> anyhow::Result<Tokens> {
    let token_endpoint = token_url(&oauth_host())?;
    let params = [
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", CLIENT_ID),
    ];
    token_request(&token_endpoint, &params).await
}

async fn token_request(token_endpoint: &str, params: &[(&str, &str)]) -> anyhow::Result<Tokens> {
    validate_kimi_https_endpoint(token_endpoint)?;
    let response = shared_http_client()
        .post(token_endpoint)
        .header(reqwest::header::USER_AGENT, auth_user_agent())
        .headers(device_header_map()?)
        .form(params)
        .send()
        .await?;
    let status = response.status();
    let text = response.text().await?;
    if !status.is_success() {
        anyhow::bail!(
            "kimi-code token request failed: {status} {}",
            redacted_body_excerpt(&text)
        );
    }
    let token_response = parse_token_response(&text)?;
    tokens_from_response(token_response)
}

fn device_authorization_url(oauth_host: &str) -> anyhow::Result<String> {
    let base = oauth_host.trim_end_matches('/');
    validate_kimi_https_endpoint(base)?;
    Ok(format!("{base}/api/oauth/device_authorization"))
}

fn token_url(oauth_host: &str) -> anyhow::Result<String> {
    let base = oauth_host.trim_end_matches('/');
    validate_kimi_https_endpoint(base)?;
    Ok(format!("{base}/api/oauth/token"))
}

fn validate_kimi_https_endpoint(endpoint: &str) -> anyhow::Result<()> {
    let url = Url::parse(endpoint)?;
    if url.scheme() != "https" {
        anyhow::bail!("kimi-code oauth endpoint must use https");
    }
    let host = url.host_str().unwrap_or_default();
    if host == "kimi.com" || host.ends_with(".kimi.com") {
        return Ok(());
    }
    anyhow::bail!("kimi-code oauth endpoint must be hosted on kimi.com");
}

fn parse_token_response(text: &str) -> anyhow::Result<TokenResponse> {
    serde_json::from_str(text).map_err(|err| {
        anyhow::anyhow!(
            "kimi-code token response was not valid JSON: {err}; body: {}",
            redacted_body_excerpt(text)
        )
    })
}

fn tokens_from_response(response: TokenResponse) -> anyhow::Result<Tokens> {
    if response.access_token.trim().is_empty() {
        anyhow::bail!("kimi-code token response missing access_token");
    }
    if response.refresh_token.trim().is_empty() {
        anyhow::bail!("kimi-code token response missing refresh_token");
    }
    let expires_in = if response.expires_in > 0 {
        response.expires_in
    } else {
        3600
    };
    let mut tokens = Tokens {
        token_type: if response.token_type.is_empty() {
            default_token_type()
        } else {
            response.token_type
        },
        refresh: response.refresh_token,
        access: response.access_token,
        expires: now_millis() + expires_in * 1000,
        scope: response.scope,
    };
    normalize(&mut tokens);
    Ok(tokens)
}

fn redacted_body_excerpt(body: &str) -> String {
    const MAX_ERROR_BODY_CHARS: usize = 1_000;
    let mut excerpt = body.chars().take(MAX_ERROR_BODY_CHARS).collect::<String>();
    if body.chars().count() > MAX_ERROR_BODY_CHARS {
        excerpt.push_str(" ...");
    }
    for field in ["access_token", "refresh_token", "access", "refresh"] {
        redact_json_string_field(&mut excerpt, field);
    }
    excerpt
}

fn redact_json_string_field(body: &mut String, field: &str) {
    let pattern = format!("\"{field}\"");
    let mut search_from = 0;
    while let Some(relative_key_start) = body[search_from..].find(&pattern) {
        let key_start = search_from + relative_key_start;
        let Some(relative_colon) = body[key_start + pattern.len()..].find(':') else {
            return;
        };
        let value_scan_start = key_start + pattern.len() + relative_colon + 1;
        let Some(relative_quote) = body[value_scan_start..].find('"') else {
            search_from = value_scan_start;
            continue;
        };
        let value_start = value_scan_start + relative_quote;
        let mut escaped = false;
        let mut value_end = None;
        for (offset, ch) in body[value_start + 1..].char_indices() {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                value_end = Some(value_start + 1 + offset);
                break;
            }
        }
        let Some(value_end) = value_end else {
            return;
        };
        body.replace_range(value_start + 1..value_end, "[redacted]");
        search_from = value_start + "\"[redacted]\"".len();
    }
}

#[cfg(test)]
mod tests {
    use super::device::{KIMI_CODE_PLATFORM, device_headers, kimi_code_user_agent};
    use super::*;

    #[test]
    fn configured_auth_dir_persists_tokens_and_device_id() {
        let auth_dir = std::env::temp_dir()
            .join(format!("roder-kimi-auth-dir-{}", std::process::id()))
            .join("tokens");
        let store = Store::with_auth_dir(auth_dir.clone());
        assert_eq!(store.path(), auth_dir.join("kimi-code.json"));
        assert_eq!(store.device_id_path(), auth_dir.join("kimi-code-device-id"));
        store
            .save(Tokens {
                refresh: "refresh".to_string(),
                ..Tokens::default()
            })
            .unwrap();
        assert_eq!(store.load().unwrap().refresh, "refresh");
        let _ = std::fs::remove_dir_all(auth_dir.parent().unwrap());
    }

    #[test]
    fn oauth_urls_validate_kimi_https_host() {
        assert_eq!(oauth_host(), DEFAULT_OAUTH_HOST);
        assert_eq!(managed_base_url(), DEFAULT_MANAGED_BASE_URL);
        assert_eq!(
            device_authorization_url(DEFAULT_OAUTH_HOST).unwrap(),
            "https://auth.kimi.com/api/oauth/device_authorization"
        );
        assert_eq!(
            token_url(DEFAULT_OAUTH_HOST).unwrap(),
            "https://auth.kimi.com/api/oauth/token"
        );
        assert!(validate_kimi_https_endpoint("https://example.com/oauth/token").is_err());
        assert!(validate_kimi_https_endpoint("http://auth.kimi.com/oauth/token").is_err());
    }

    #[test]
    fn token_response_parsing_and_error_redaction() {
        let tokens = tokens_from_response(TokenResponse {
            access_token: "access".into(),
            refresh_token: "refresh".into(),
            expires_in: 120,
            token_type: "Bearer".into(),
            scope: "kimi".into(),
        })
        .unwrap();
        assert_eq!(tokens.access, "access");
        assert!(tokens.expires > now_millis());

        let raw = r#"{"access_token":"secret-a","refresh_token":"secret-r"}{"extra":true}"#;
        let err = parse_token_response(raw).unwrap_err().to_string();
        assert!(err.contains("[redacted]"));
        assert!(!err.contains("secret-a") && !err.contains("secret-r"));
    }

    #[test]
    fn device_and_inference_headers_include_platform_version_and_user_agent() {
        let headers = device_headers().unwrap();
        assert!(
            headers
                .iter()
                .any(|(n, v)| *n == "X-Msh-Platform" && v == KIMI_CODE_PLATFORM)
        );
        assert!(
            headers
                .iter()
                .any(|(n, v)| *n == "X-Msh-Version" && v == RODER_VERSION)
        );
        let inf = inference_headers().unwrap();
        assert!(
            inf.iter()
                .any(|(n, v)| n == "User-Agent" && v == &kimi_code_user_agent())
        );
        assert!(inf.iter().any(|(n, _)| n == "X-Msh-Device-Id"));
    }
}
