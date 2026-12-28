//! Browser sign-in for Roder Cloud (device flow, RFC 8628).

use std::time::{Duration, Instant};

use anyhow::{Context, bail, ensure};
use roder_api::catalog::PROVIDER_RODER_CLOUD;
use roder_http_kit::shared_http_client;
use serde::Deserialize;
use serde_json::json;

pub const DEFAULT_WEB_URL: &str = "https://roder.cloud";
const TIMEOUT: Duration = Duration::from_secs(15);

/// The Roder Cloud site, from `RODER_CLOUD_WEB_URL` or the public one.
pub fn web_url() -> String {
    trimmed(std::env::var("RODER_CLOUD_WEB_URL").ok()).unwrap_or_else(|| DEFAULT_WEB_URL.into())
}

/// A setting without surrounding space or trailing slashes, unless it is empty.
pub(crate) fn trimmed(value: Option<String>) -> Option<String> {
    let value = value?.trim().trim_end_matches('/').to_string();
    (!value.is_empty()).then_some(value)
}

/// A signed-in account. `api_key` is a secret.
#[derive(Clone, Deserialize)]
pub struct Account {
    pub api_key: String,
    pub account: String,
    /// Who pays: `Personal` or an organization's name.
    pub workspace: String,
}

#[derive(Deserialize)]
struct Started {
    device_code: String,
    user_code: String,
    expires_in: u64,
    interval: u64,
}

#[derive(Deserialize)]
struct Refusal {
    error: String,
}

/// What to show a person while the sign-in waits for them.
pub struct Prompt<'a> {
    pub url: &'a str,
    pub code: &'a str,
    /// Why the browser did not open, if it did not.
    pub browser_error: Option<String>,
}

/// Open the browser and sign in.
pub async fn login(web_url: &str, show: impl FnOnce(Prompt<'_>)) -> anyhow::Result<Account> {
    login_with(web_url, |url| open::that_detached(url), show).await
}

async fn login_with(
    web_url: &str,
    browse: impl FnOnce(&str) -> std::io::Result<()>,
    show: impl FnOnce(Prompt<'_>),
) -> anyhow::Result<Account> {
    let host = gethostname::gethostname();
    let response = shared_http_client()
        .post(format!("{web_url}/v1/device/code"))
        .timeout(TIMEOUT)
        .json(&json!({ "client_name": format!("Roder on {}", host.to_string_lossy()) }))
        .send()
        .await
        .with_context(|| format!("could not reach Roder Cloud at {web_url}"))?;
    let status = response.status();
    ensure!(
        status != reqwest::StatusCode::NOT_FOUND,
        "Roder Cloud models are not available at {web_url} yet"
    );
    ensure!(
        status != reqwest::StatusCode::TOO_MANY_REQUESTS,
        "too many sign-in attempts; try again in ten minutes"
    );
    ensure!(
        status.is_success(),
        "Roder Cloud could not start a sign-in: {status}"
    );
    let started: Started = response.json().await?;
    ensure!(
        started
            .user_code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "Roder Cloud sent an invalid sign-in code"
    );
    // Built here, so that the server cannot choose what opens.
    let url = format!("{web_url}/connect/device?code={}", started.user_code);
    let browser_error = browse(&url).err().map(|err| err.to_string());
    show(Prompt {
        url: &url,
        code: &started.user_code,
        browser_error,
    });

    let deadline = Instant::now() + Duration::from_secs(started.expires_in);
    let mut interval = Duration::from_secs(started.interval.max(1));
    while Instant::now() < deadline {
        tokio::time::sleep(interval).await;
        let sent = shared_http_client()
            .post(format!("{web_url}/v1/device/token"))
            .timeout(TIMEOUT)
            .json(&json!({ "device_code": started.device_code }))
            .send()
            .await;
        // A dropped connection does not end the sign-in.
        let Ok(response) = sent else { continue };
        if response.status().is_success() {
            return response
                .json()
                .await
                .context("Roder Cloud sent an unreadable account");
        }
        if response.status().is_server_error() {
            continue;
        }
        let refusal: Refusal = response
            .json()
            .await
            .context("Roder Cloud sent an unreadable answer")?;
        match refusal.error.as_str() {
            "authorization_pending" => {}
            "slow_down" => interval += Duration::from_secs(5),
            "access_denied" => bail!("sign-in was cancelled in the browser"),
            "expired_token" => break,
            other => bail!("Roder Cloud refused the sign-in: {other}"),
        }
    }
    bail!("the sign-in expired; try again")
}

/// Delete a key made by signing in. Roder Cloud keeps keys that were made by hand.
pub async fn revoke(web_url: &str, api_key: &str) -> anyhow::Result<()> {
    let response = shared_http_client()
        .delete(format!("{web_url}/v1/key"))
        .timeout(TIMEOUT)
        .bearer_auth(api_key)
        .send()
        .await?;
    let gone = response.status() == reqwest::StatusCode::UNAUTHORIZED;
    ensure!(
        gone || response.status().is_success(),
        "Roder Cloud answered {}",
        response.status()
    );
    Ok(())
}

/// The key in use: one from the environment, or the one saved by signing in.
pub fn api_key() -> Option<String> {
    ["RODER_CLOUD_API_KEY", "RODER_CLOUD_TOKEN"]
        .iter()
        .find_map(|name| trimmed(std::env::var(name).ok()))
        .or_else(|| roder_config::provider_api_key(PROVIDER_RODER_CLOUD))
}

/// Save a signed-in account and load its models. Returns how many there are.
pub async fn save_account(account: &Account) -> anyhow::Result<usize> {
    roder_config::save_provider_api_key(PROVIDER_RODER_CLOUD, &account.api_key)?;
    let configured = roder_config::load_config()
        .ok()
        .and_then(|cfg| cfg.providers.get(PROVIDER_RODER_CLOUD)?.base_url.clone())
        .or_else(|| std::env::var("RODER_CLOUD_BASE_URL").ok());
    let base_url = trimmed(configured).unwrap_or_else(|| format!("{}/v1", web_url()));
    // The model list loads again later if this fails.
    let models = crate::engine::refresh_models(&base_url).await;
    Ok(models.map_or(0, |models| models.len()))
}

/// Forget the saved key, and delete it from the account when it came from a sign-in.
pub async fn logout() -> anyhow::Result<()> {
    let saved = roder_config::provider_api_key(PROVIDER_RODER_CLOUD);
    roder_config::delete_provider_api_key(PROVIDER_RODER_CLOUD)?;
    if let Some(key) = saved {
        revoke(&web_url(), &key).await.with_context(|| {
            format!(
                "signed out here, but the key could not be deleted; revoke it at {}/inference",
                web_url()
            )
        })?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "auth_tests.rs"]
pub(crate) mod tests;
