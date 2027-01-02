//! Sign-in for Grok models on an xAI account.
//!
//! Roder's own sign-in comes first. Without one, an xAI session that the Grok
//! Build CLI keeps on this machine is used read-only.

use std::future::Future;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};

mod browser;
mod grok_build;
mod store;
#[cfg(test)]
mod tests;

use browser::open_browser;
use grok_build::Session;
pub use store::Store;

const ISSUER: &str = "https://auth.x.ai";
const DISCOVERY_URL: &str = "https://auth.x.ai/.well-known/openid-configuration";
const CLIENT_ID: &str = "b1a00492-073a-47ea-816f-4c329264a828";
const SCOPE: &str = "openid profile email offline_access grok-cli:access api:access";
const REFRESH_EXPIRY_SKEW_MILLIS: i64 = 3 * 60 * 1000;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

fn auth_client() -> Client {
    Client::builder()
        .user_agent("Roder/1.0 (+https://roder.sh)")
        .timeout(REQUEST_TIMEOUT)
        .build()
        .expect("failed to construct reqwest client for xAI SuperGrok auth")
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Tokens {
    #[serde(rename = "type", default = "default_token_type")]
    pub token_type: String,
    #[serde(default)]
    pub refresh: String,
    #[serde(default)]
    pub access: String,
    #[serde(default)]
    pub expires: i64,
    #[serde(default)]
    pub id_token: String,
    #[serde(default)]
    pub email: String,
}

#[derive(Debug, Clone, Deserialize)]
struct DiscoveryDocument {
    issuer: String,
    token_endpoint: String,
    device_authorization_endpoint: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct TokenResponse {
    #[serde(default)]
    id_token: String,
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    refresh_token: String,
    #[serde(default)]
    expires_in: i64,
    #[serde(default)]
    token_type: String,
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

#[derive(Debug, Default, Deserialize)]
struct Claims {
    #[serde(default)]
    email: String,
}

/// Who Grok requests run as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// Empty when the sign-in does not say.
    pub email: String,
    pub source: AccountSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountSource {
    /// `roder auth login supergrok`.
    Roder,
    /// The Grok Build CLI's own xAI sign-in.
    GrokBuild,
}

/// A bearer token for the xAI API, refreshed first when it is about to expire.
pub async fn access_token() -> anyhow::Result<String> {
    let store = Store::new();
    let tokens = store.load()?;
    if is_current(&tokens) {
        return Ok(tokens.access);
    }
    if !tokens.refresh.is_empty() {
        return renew_detached(store, is_current).await;
    }
    let problem = match grok_build::session() {
        Session::Ready { access, .. } => return Ok(access),
        Session::Expired => "the Grok Build sign-in has expired; open `grok` to renew it, or run",
        Session::NotXai => {
            "Grok Build is signed in without an xAI account, which the xAI API does not accept; run"
        }
        Session::Missing => "not signed in to Grok; run",
    };
    anyhow::bail!("{problem} `{}`", login_command())
}

/// A different token to retry with after xAI refused `rejected`, or `None`
/// when there is no other.
pub async fn replace_rejected(rejected: &str) -> anyhow::Result<Option<String>> {
    let store = Store::new();
    if !store.load()?.refresh.is_empty() {
        let rejected = rejected.to_string();
        // Another process may have replaced the token already.
        return renew_detached(store, move |tokens| {
            is_current(tokens) && tokens.access != rejected
        })
        .await
        .map(Some);
    }
    Ok(match grok_build::session() {
        Session::Ready { access, .. } if access != rejected => Some(access),
        _ => None,
    })
}

/// Runs the refresh to completion even if the turn that needed it is
/// cancelled: xAI has already retired the old refresh token by the time it
/// answers, so dropping the answer would sign the user out.
async fn renew_detached(
    store: Store,
    usable: impl Fn(&Tokens) -> bool + Send + 'static,
) -> anyhow::Result<String> {
    tokio::spawn(async move { renew(&store, usable, refresh).await }).await?
}

/// Refreshes the stored sign-in under its lock, unless it became `usable`
/// while waiting.
async fn renew<F>(
    store: &Store,
    usable: impl Fn(&Tokens) -> bool,
    refresh: impl FnOnce(String) -> F,
) -> anyhow::Result<String>
where
    F: Future<Output = anyhow::Result<Tokens>>,
{
    let _lock = store.lock().await?;
    let tokens = store.load()?;
    if usable(&tokens) {
        return Ok(tokens.access);
    }
    if tokens.refresh.is_empty() {
        anyhow::bail!("signed out of Grok; run `{}`", login_command());
    }
    let mut refreshed = refresh(tokens.refresh.clone()).await?;
    if refreshed.refresh.is_empty() {
        refreshed.refresh = tokens.refresh;
    }
    if refreshed.email.is_empty() {
        refreshed.email = tokens.email;
    }
    let access = refreshed.access.clone();
    store.save(refreshed)?;
    Ok(access)
}

fn is_current(tokens: &Tokens) -> bool {
    !tokens.access.is_empty() && tokens.expires > now_millis() + REFRESH_EXPIRY_SKEW_MILLIS
}

fn login_command() -> String {
    roder_api::cli_identity::auth_login_command("supergrok")
}

pub async fn device_flow() -> anyhow::Result<(Tokens, Option<String>)> {
    let discovery = discover().await?;
    let device_endpoint = discovery
        .device_authorization_endpoint
        .clone()
        .ok_or_else(|| {
            anyhow::anyhow!("supergrok device authorization endpoint not available in discovery")
        })?;
    validate_xai_https_endpoint(&device_endpoint)?;

    let client = auth_client();
    let params = [("client_id", CLIENT_ID), ("scope", SCOPE)];
    let response = client.post(&device_endpoint).form(&params).send().await?;
    let status = response.status();
    let text = response.text().await?;
    if !status.is_success() {
        anyhow::bail!(
            "supergrok device authorization request failed: {status} {}",
            text.trim()
        );
    }
    let device_auth: DeviceAuthorizationResponse = serde_json::from_str(&text).map_err(|e| {
        anyhow::anyhow!("supergrok device authorization response was not valid JSON: {e}")
    })?;

    let verification_uri = device_auth
        .verification_uri_complete
        .as_ref()
        .unwrap_or(&device_auth.verification_uri);
    eprintln!("Grok Build sign-in");
    eprintln!("User code: {}", device_auth.user_code);
    eprintln!("Open: {verification_uri}");
    open_browser(verification_uri).or_else(|err| {
        eprintln!("Could not open browser automatically: {err}");
        Ok::<(), anyhow::Error>(())
    })?;

    let token = poll_device_token(
        &discovery.token_endpoint,
        &device_auth.device_code,
        device_auth.interval,
        device_auth.expires_in,
    )
    .await?;
    let store = Store::new();
    {
        let _lock = store.lock().await?;
        store.save(token.clone())?;
    }
    let email = if token.email.trim().is_empty() {
        None
    } else {
        Some(token.email.clone())
    };
    Ok((token, email))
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
    let client = auth_client();
    loop {
        if Instant::now() >= expires_at {
            anyhow::bail!("supergrok device sign-in expired");
        }
        let params = [
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("device_code", device_code),
            ("client_id", CLIENT_ID),
        ];
        let answer = async {
            let response = client.post(token_endpoint).form(&params).send().await?;
            Ok::<_, reqwest::Error>((response.status(), response.text().await?))
        }
        .await;
        // A dropped connection or timeout says nothing about the sign-in.
        let Ok((status, text)) = answer else {
            tokio::time::sleep(Duration::from_secs(interval)).await;
            continue;
        };
        if status.is_success() {
            let token_response = parse_token_response(&text)?;
            return tokens_from_response(token_response);
        }
        let error: DeviceTokenErrorResponse = match serde_json::from_str(&text) {
            Ok(e) => e,
            Err(_) => {
                anyhow::bail!(
                    "supergrok device token request failed: {status} {}",
                    text.trim()
                );
            }
        };
        match error.error.as_str() {
            "authorization_pending" => {
                tokio::time::sleep(Duration::from_secs(interval)).await;
            }
            "slow_down" => {
                interval = (interval + 5).min(max_interval);
                tokio::time::sleep(Duration::from_secs(interval)).await;
            }
            "expired_token" => {
                anyhow::bail!("supergrok device sign-in expired (expired_token)");
            }
            other => {
                let desc = error.error_description.as_deref().unwrap_or(other);
                anyhow::bail!("supergrok device sign-in error: {desc}");
            }
        }
    }
}

/// The account Grok requests would use, without contacting xAI.
pub async fn status() -> anyhow::Result<Option<Account>> {
    let tokens = Store::new().load()?;
    if !tokens.refresh.is_empty() || is_current(&tokens) {
        return Ok(Some(Account {
            email: tokens.email,
            source: AccountSource::Roder,
        }));
    }
    Ok(match grok_build::session() {
        Session::Ready { email, .. } => Some(Account {
            email,
            source: AccountSource::GrokBuild,
        }),
        _ => None,
    })
}

/// Forgets Roder's own sign-in. Grok Build's is left alone.
pub async fn logout() -> anyhow::Result<()> {
    let store = Store::new();
    let _lock = store.lock().await?;
    store.delete()
}

async fn discover() -> anyhow::Result<DiscoveryDocument> {
    let response = auth_client().get(DISCOVERY_URL).send().await?;
    let status = response.status();
    let text = response.text().await?;
    if !status.is_success() {
        anyhow::bail!("supergrok discovery failed: {status} {}", text.trim());
    }
    let discovery: DiscoveryDocument = serde_json::from_str(&text)?;
    validate_discovery(&discovery)?;
    Ok(discovery)
}

fn validate_discovery(discovery: &DiscoveryDocument) -> anyhow::Result<()> {
    if discovery.issuer != ISSUER {
        anyhow::bail!("supergrok discovery issuer mismatch");
    }
    validate_xai_https_endpoint(&discovery.token_endpoint)?;
    if let Some(ref device_ep) = discovery.device_authorization_endpoint {
        validate_xai_https_endpoint(device_ep)?;
    }
    Ok(())
}

fn validate_xai_https_endpoint(endpoint: &str) -> anyhow::Result<()> {
    let url = Url::parse(endpoint)?;
    if url.scheme() != "https" {
        anyhow::bail!("supergrok oauth endpoint must use https");
    }
    let host = url.host_str().unwrap_or_default();
    if host == "x.ai" || host.ends_with(".x.ai") {
        return Ok(());
    }
    anyhow::bail!("supergrok oauth endpoint must be hosted on x.ai");
}

async fn refresh(refresh_token: String) -> anyhow::Result<Tokens> {
    let discovery = discover().await?;
    let params = [
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token.as_str()),
        ("client_id", CLIENT_ID),
    ];
    token_request(&discovery.token_endpoint, &params).await
}

async fn token_request(token_endpoint: &str, params: &[(&str, &str)]) -> anyhow::Result<Tokens> {
    validate_xai_https_endpoint(token_endpoint)?;
    let response = auth_client()
        .post(token_endpoint)
        .form(params)
        .send()
        .await?;
    let status = response.status();
    let text = response.text().await?;
    if !status.is_success() {
        if serde_json::from_str::<DeviceTokenErrorResponse>(&text)
            .is_ok_and(|body| body.error == "invalid_grant")
        {
            anyhow::bail!("the Grok sign-in has ended; run `{}`", login_command());
        }
        anyhow::bail!(
            "supergrok token request failed: {status} {}",
            redacted_body_excerpt(&text)
        );
    }
    let token_response = parse_token_response(&text)?;
    tokens_from_response(token_response)
}

fn parse_token_response(text: &str) -> anyhow::Result<TokenResponse> {
    serde_json::from_str(text).map_err(|err| {
        anyhow::anyhow!(
            "supergrok token response was not valid JSON: {err}; body: {}",
            redacted_body_excerpt(text)
        )
    })
}

fn tokens_from_response(response: TokenResponse) -> anyhow::Result<Tokens> {
    if response.access_token.trim().is_empty() {
        anyhow::bail!("supergrok token response missing access_token");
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
        email: parse_email_claim(&response.id_token).unwrap_or_default(),
        id_token: response.id_token,
    };
    normalize(&mut tokens);
    Ok(tokens)
}

fn parse_email_claim(token: &str) -> Option<String> {
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .ok()?;
    let claims: Claims = serde_json::from_slice(&bytes).ok()?;
    (!claims.email.trim().is_empty()).then_some(claims.email)
}

fn redacted_body_excerpt(body: &str) -> String {
    const MAX_ERROR_BODY_CHARS: usize = 1_000;
    let mut excerpt = body.chars().take(MAX_ERROR_BODY_CHARS).collect::<String>();
    if body.chars().count() > MAX_ERROR_BODY_CHARS {
        excerpt.push_str(" ...");
    }
    for field in [
        "access_token",
        "refresh_token",
        "id_token",
        "access",
        "refresh",
    ] {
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

fn normalize(tokens: &mut Tokens) {
    if tokens.token_type.is_empty() {
        tokens.token_type = default_token_type();
    }
    tokens.refresh = tokens.refresh.trim().to_string();
    tokens.access = tokens.access.trim().to_string();
    tokens.email = tokens.email.trim().to_string();
}

fn default_token_type() -> String {
    "oauth".to_string()
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_else(|_| Duration::from_secs(0))
        .as_millis() as i64
}
