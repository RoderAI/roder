//! OAuth2 service-account token minting for Vertex AI (roadmap phase 92).
//!
//! Signs an RS256 JWT-bearer assertion with the service-account private key
//! and exchanges it at the OAuth token endpoint for a ~1h access token.
//! Credentials come from `GOOGLE_APPLICATION_CREDENTIALS` (file path) or
//! inline `VERTEX_CREDENTIALS_JSON`. Tokens are cached and refreshed 60
//! seconds before expiry. Secrets never appear in errors or `Debug` output.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use serde_json::json;

pub const CREDENTIALS_PATH_ENV: &str = "GOOGLE_APPLICATION_CREDENTIALS";
pub const CREDENTIALS_JSON_ENV: &str = "VERTEX_CREDENTIALS_JSON";

const DEFAULT_TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";
const CLOUD_PLATFORM_SCOPE: &str = "https://www.googleapis.com/auth/cloud-platform";
const EXPIRY_SLACK: Duration = Duration::from_secs(60);
/// Tolerates clock skew between this host and the token endpoint.
const IAT_SKEW: Duration = Duration::from_secs(10);
const TOKEN_LIFETIME: Duration = Duration::from_secs(3600);

pub fn missing_credentials_error() -> anyhow::Error {
    anyhow::anyhow!(
        "Vertex AI credentials are missing; set {CREDENTIALS_PATH_ENV} to a service-account \
         JSON file or {CREDENTIALS_JSON_ENV} to inline service-account JSON"
    )
}

#[derive(Clone, Deserialize)]
pub struct ServiceAccountCredentials {
    #[serde(rename = "type")]
    kind: String,
    pub client_email: String,
    private_key: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    token_uri: Option<String>,
}

impl std::fmt::Debug for ServiceAccountCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServiceAccountCredentials")
            .field("kind", &self.kind)
            .field("client_email", &self.client_email)
            .field("private_key", &"<redacted>")
            .field("project_id", &self.project_id)
            .field("token_uri", &self.token_uri)
            .finish()
    }
}

impl ServiceAccountCredentials {
    /**
     * Parses service-account JSON from the inline value or the file at
     * `credentials_path` (inline wins). `Ok(None)` when neither is set;
     * `Err` when a source is set but unreadable or not a service account.
     */
    pub fn resolve(
        credentials_json: Option<&str>,
        credentials_path: Option<&str>,
    ) -> anyhow::Result<Option<Self>> {
        let (text, source) = if let Some(inline) = credentials_json {
            (inline.to_string(), CREDENTIALS_JSON_ENV.to_string())
        } else if let Some(path) = credentials_path {
            let text = std::fs::read_to_string(path).map_err(|error| {
                anyhow::anyhow!("failed to read {CREDENTIALS_PATH_ENV} file: {error}")
            })?;
            (text, format!("{CREDENTIALS_PATH_ENV} file"))
        } else {
            return Ok(None);
        };
        let credentials: Self = serde_json::from_str(&text)
            .map_err(|_| anyhow::anyhow!("{source} is not valid service-account JSON"))?;
        anyhow::ensure!(
            credentials.kind == "service_account",
            "{source} has credential type {:?}; Vertex AI needs a service_account key",
            credentials.kind
        );
        anyhow::ensure!(
            !credentials.client_email.is_empty() && !credentials.private_key.is_empty(),
            "{source} is missing client_email or private_key"
        );
        Ok(Some(credentials))
    }
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    expires_in: Option<u64>,
}

struct CachedToken {
    token: String,
    expires_at: Instant,
}

/// Cached service-account token source.
pub struct ServiceAccountTokenSource {
    credentials_json: Option<String>,
    credentials_path: Option<String>,
    /// Overrides both the JWT `aud` claim and the exchange URL (fake tests).
    token_endpoint_override: Option<String>,
    /**
     * Held across the mint so a burst of concurrent turns at startup or the
     * refresh boundary coalesces onto one token-endpoint round trip instead
     * of each minting (and overwriting) its own token.
     */
    cache: tokio::sync::Mutex<Option<CachedToken>>,
}

impl ServiceAccountTokenSource {
    pub fn new(
        credentials_json: Option<String>,
        credentials_path: Option<String>,
        token_endpoint_override: Option<String>,
    ) -> Self {
        Self {
            credentials_json,
            credentials_path,
            token_endpoint_override,
            cache: tokio::sync::Mutex::new(None),
        }
    }

    /// Whether a credential source looks present without minting (used for
    /// `auth_configured` hints; never performs network I/O).
    pub fn looks_configured(&self) -> bool {
        self.credentials_json.is_some()
            || self
                .credentials_path
                .as_ref()
                .is_some_and(|path| std::path::Path::new(path).is_file())
    }

    /// Project id from the credentials JSON, used when `VERTEX_PROJECT` is
    /// not set.
    pub fn project_from_credentials(&self) -> Option<String> {
        ServiceAccountCredentials::resolve(
            self.credentials_json.as_deref(),
            self.credentials_path.as_deref(),
        )
        .ok()
        .flatten()
        .and_then(|credentials| credentials.project_id)
    }

    /// Returns a valid access token, minting when the cache is empty or
    /// within the expiry slack.
    pub async fn access_token(&self) -> anyhow::Result<String> {
        // Hold the guard across the mint so queued callers re-check the cache
        // and reuse the freshly minted token instead of minting again.
        let mut cache = self.cache.lock().await;
        if let Some(cached) = cache.as_ref()
            && Instant::now() + EXPIRY_SLACK < cached.expires_at
        {
            return Ok(cached.token.clone());
        }
        let credentials = ServiceAccountCredentials::resolve(
            self.credentials_json.as_deref(),
            self.credentials_path.as_deref(),
        )?
        .ok_or_else(missing_credentials_error)?;
        let (token, expires_in) = self.mint(&credentials).await?;
        let expires_at = Instant::now() + Duration::from_secs(expires_in.unwrap_or(3600));
        *cache = Some(CachedToken {
            token: token.clone(),
            expires_at,
        });
        Ok(token)
    }

    fn token_endpoint<'a>(&'a self, credentials: &'a ServiceAccountCredentials) -> &'a str {
        if let Some(endpoint) = self.token_endpoint_override.as_deref() {
            return endpoint;
        }
        credentials
            .token_uri
            .as_deref()
            .filter(|uri| !uri.is_empty())
            .unwrap_or(DEFAULT_TOKEN_ENDPOINT)
    }

    async fn mint(
        &self,
        credentials: &ServiceAccountCredentials,
    ) -> anyhow::Result<(String, Option<u64>)> {
        let endpoint = self.token_endpoint(credentials);
        let assertion = signed_jwt_assertion(credentials, endpoint, unix_now())?;
        let response = roder_http_kit::shared_http_client()
            .post(endpoint)
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                ("assertion", assertion.as_str()),
            ])
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            // Surface only the OAuth error code; bodies can carry credential
            // hints and must never be echoed.
            let code = response
                .json::<serde_json::Value>()
                .await
                .ok()
                .and_then(|body| body.get("error")?.as_str().map(str::to_string));
            anyhow::bail!(token_exchange_error(status.as_u16(), code.as_deref()));
        }
        let token: TokenResponse = response.json().await?;
        anyhow::ensure!(
            !token.access_token.is_empty(),
            "Vertex AI token endpoint returned an empty access token"
        );
        Ok((token.access_token, token.expires_in))
    }
}

fn token_exchange_error(status: u16, code: Option<&str>) -> String {
    let hint = match code {
        Some("invalid_grant") => {
            "; check the host clock and that the service-account key is not revoked or deleted"
        }
        Some("access_denied") => {
            "; grant the service account access to Vertex AI (e.g. roles/aiplatform.user)"
        }
        _ => "",
    };
    match code {
        Some(code) => {
            format!("Vertex AI token exchange failed with {status} ({code}){hint}")
        }
        None => format!("Vertex AI token exchange failed with {status}"),
    }
}

/// Builds and RS256-signs the JWT-bearer assertion for the token grant.
fn signed_jwt_assertion(
    credentials: &ServiceAccountCredentials,
    audience: &str,
    issued_at: u64,
) -> anyhow::Result<String> {
    let header = URL_SAFE_NO_PAD.encode(json!({ "alg": "RS256", "typ": "JWT" }).to_string());
    let iat = issued_at.saturating_sub(IAT_SKEW.as_secs());
    let claims = URL_SAFE_NO_PAD.encode(
        json!({
            "iss": credentials.client_email,
            "scope": CLOUD_PLATFORM_SCOPE,
            "aud": audience,
            "iat": iat,
            "exp": iat + TOKEN_LIFETIME.as_secs(),
        })
        .to_string(),
    );
    let message = format!("{header}.{claims}");
    let signature = rs256_sign(&credentials.private_key, message.as_bytes())?;
    Ok(format!("{message}.{}", URL_SAFE_NO_PAD.encode(signature)))
}

fn rs256_sign(private_key_pem: &str, message: &[u8]) -> anyhow::Result<Vec<u8>> {
    let der = pkcs8_der_from_pem(private_key_pem)?;
    let key_pair = ring::signature::RsaKeyPair::from_pkcs8(&der)
        .map_err(|_| anyhow::anyhow!("service-account private_key is not a usable RSA key"))?;
    let mut signature = vec![0_u8; key_pair.public().modulus_len()];
    key_pair
        .sign(
            &ring::signature::RSA_PKCS1_SHA256,
            &ring::rand::SystemRandom::new(),
            message,
            &mut signature,
        )
        .map_err(|_| anyhow::anyhow!("RS256 signing with the service-account key failed"))?;
    Ok(signature)
}

fn pkcs8_der_from_pem(pem: &str) -> anyhow::Result<Vec<u8>> {
    let mut reader = std::io::BufReader::new(pem.as_bytes());
    rustls_pemfile::pkcs8_private_keys(&mut reader)
        .next()
        .and_then(Result::ok)
        .map(|key| key.secret_pkcs8_der().to_vec())
        .ok_or_else(|| {
            anyhow::anyhow!("service-account private_key is not a PKCS#8 PEM private key")
        })
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
#[path = "auth_tests.rs"]
pub(crate) mod auth_tests;

#[cfg(test)]
pub(crate) use auth_tests::test_credentials;
