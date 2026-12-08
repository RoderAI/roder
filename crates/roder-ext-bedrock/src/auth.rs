use std::time::SystemTime;

use aws_config::BehaviorVersion;
use aws_config::meta::region::RegionProviderChain;
use aws_credential_types::Credentials;
use aws_credential_types::provider::ProvideCredentials;
use aws_sigv4::http_request::{SignableBody, SignableRequest, SigningSettings, sign};
use aws_sigv4::sign::v4;
use aws_smithy_runtime_api::client::identity::Identity;
use http::{HeaderMap, HeaderName, HeaderValue};
use roder_api::catalog::PROVIDER_BEDROCK;

pub const DEFAULT_BEDROCK_REGION: &str = "us-east-1";
const BEDROCK_DEFAULT_BASE_PREFIX: &str = "https://bedrock-runtime.";
const BEDROCK_CREDENTIAL_CHAIN_MARKER: &str = "__aws_credential_chain__";

/// Configuration for the upstream Amazon Bedrock inference provider.
#[derive(Clone, Default)]
pub struct BedrockConfig {
    /// Bearer API key for Bedrock API-key auth (`AWS_BEARER_TOKEN_BEDROCK`).
    pub bearer_token: Option<String>,
    /// Explicit AWS access key ID (`AWS_ACCESS_KEY_ID`).
    pub access_key_id: Option<String>,
    /// Explicit AWS secret access key (`AWS_SECRET_ACCESS_KEY`).
    pub secret_access_key: Option<String>,
    /// Explicit AWS session token (`AWS_SESSION_TOKEN`).
    pub session_token: Option<String>,
    /// AWS named profile (`AWS_PROFILE`).
    pub profile: Option<String>,
    /// AWS region (`AWS_REGION` / `AWS_DEFAULT_REGION`), falling back to profile region or `us-east-1`.
    pub region: Option<String>,
    /// Optional endpoint override (`BEDROCK_BASE_URL` / `RODER_BEDROCK_BASE_URL`).
    pub base_url: Option<String>,
    /// Force HTTP/1.1 instead of HTTP/2 (`AWS_BEDROCK_FORCE_HTTP1=1`).
    pub force_http1: bool,
}

impl std::fmt::Debug for BedrockConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BedrockConfig")
            .field(
                "bearer_token",
                &self.bearer_token.as_ref().map(|_| "<redacted>"),
            )
            .field("access_key_id", &self.access_key_id)
            .field(
                "secret_access_key",
                &self.secret_access_key.as_ref().map(|_| "<redacted>"),
            )
            .field(
                "session_token",
                &self.session_token.as_ref().map(|_| "<redacted>"),
            )
            .field("profile", &self.profile)
            .field("region", &self.region)
            .field("base_url", &self.base_url)
            .field("force_http1", &self.force_http1)
            .finish()
    }
}

impl BedrockConfig {
    /// Reads Bedrock configuration from standard AWS / Bedrock environment variables.
    pub fn from_env() -> Self {
        Self {
            bearer_token: env_nonempty("AWS_BEARER_TOKEN_BEDROCK")
                .or_else(|| roder_config::provider_api_key(PROVIDER_BEDROCK)),
            access_key_id: env_nonempty("AWS_ACCESS_KEY_ID"),
            secret_access_key: env_nonempty("AWS_SECRET_ACCESS_KEY"),
            session_token: env_nonempty("AWS_SESSION_TOKEN"),
            profile: env_nonempty("AWS_PROFILE"),
            region: env_nonempty("AWS_REGION").or_else(|| env_nonempty("AWS_DEFAULT_REGION")),
            base_url: env_nonempty("BEDROCK_BASE_URL")
                .or_else(|| env_nonempty("RODER_BEDROCK_BASE_URL")),
            force_http1: env_nonempty("AWS_BEDROCK_FORCE_HTTP1").as_deref() == Some("1"),
        }
    }

    /// True if explicit config fields or AWS environment signals suggest credentials may be available.
    pub fn looks_configured(&self) -> bool {
        nonempty(self.bearer_token.as_deref()).is_some()
            || (nonempty(self.access_key_id.as_deref()).is_some()
                && nonempty(self.secret_access_key.as_deref()).is_some())
            || nonempty(self.profile.as_deref()).is_some()
            || env_nonempty("AWS_BEARER_TOKEN_BEDROCK").is_some()
            || (env_nonempty("AWS_ACCESS_KEY_ID").is_some()
                && env_nonempty("AWS_SECRET_ACCESS_KEY").is_some())
            || env_nonempty("AWS_PROFILE").is_some()
            || env_nonempty("AWS_WEB_IDENTITY_TOKEN_FILE").is_some()
            || env_nonempty("AWS_CONTAINER_CREDENTIALS_RELATIVE_URI").is_some()
            || env_nonempty("AWS_CONTAINER_CREDENTIALS_FULL_URI").is_some()
            || roder_config::provider_api_key(PROVIDER_BEDROCK).is_some()
    }

    pub fn resolved_force_http1(&self) -> bool {
        self.force_http1 || env_nonempty("AWS_BEDROCK_FORCE_HTTP1").as_deref() == Some("1")
    }

    fn effective_bearer(&self) -> Option<String> {
        nonempty(self.bearer_token.as_deref())
            .filter(|v| *v != BEDROCK_CREDENTIAL_CHAIN_MARKER)
            .map(str::to_string)
            .or_else(|| env_nonempty("AWS_BEARER_TOKEN_BEDROCK"))
            .or_else(|| {
                roder_config::provider_api_key(PROVIDER_BEDROCK)
                    .filter(|v| v != BEDROCK_CREDENTIAL_CHAIN_MARKER)
            })
    }

    fn effective_static_keys(&self) -> Option<(String, String, Option<String>)> {
        let ak = nonempty(self.access_key_id.as_deref())
            .map(str::to_string)
            .or_else(|| env_nonempty("AWS_ACCESS_KEY_ID"))?;
        let sk = nonempty(self.secret_access_key.as_deref())
            .map(str::to_string)
            .or_else(|| env_nonempty("AWS_SECRET_ACCESS_KEY"))?;
        let session = nonempty(self.session_token.as_deref())
            .map(str::to_string)
            .or_else(|| env_nonempty("AWS_SESSION_TOKEN"));
        Some((ak, sk, session))
    }

    fn effective_profile(&self) -> Option<String> {
        nonempty(self.profile.as_deref())
            .map(str::to_string)
            .or_else(|| env_nonempty("AWS_PROFILE"))
    }

    fn effective_explicit_region(&self) -> Option<String> {
        nonempty(self.region.as_deref())
            .map(str::to_string)
            .or_else(|| env_nonempty("AWS_REGION"))
            .or_else(|| env_nonempty("AWS_DEFAULT_REGION"))
    }
}

/// Resolved Bedrock authentication mode plus resolved AWS region.
#[derive(Clone)]
pub enum ResolvedBedrockAuth {
    Bearer {
        token: String,
        region: String,
    },
    SigV4 {
        credentials: Credentials,
        region: String,
    },
}

impl ResolvedBedrockAuth {
    pub fn region(&self) -> &str {
        match self {
            Self::Bearer { region, .. } | Self::SigV4 { region, .. } => region,
        }
    }

    pub fn secret_for_redaction(&self) -> &str {
        match self {
            Self::Bearer { token, .. } => token,
            Self::SigV4 { credentials, .. } => credentials.secret_access_key(),
        }
    }
}

impl std::fmt::Debug for ResolvedBedrockAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bearer { region, .. } => f
                .debug_struct("Bearer")
                .field("region", region)
                .field("token", &"<redacted>")
                .finish(),
            Self::SigV4 {
                credentials,
                region,
            } => f
                .debug_struct("SigV4")
                .field("region", region)
                .field("access_key_id", &credentials.access_key_id())
                .field("secret_access_key", &"<redacted>")
                .finish(),
        }
    }
}

fn env_nonempty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .and_then(|value| nonempty(Some(&value)).map(str::to_string))
}

fn nonempty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|trimmed| !trimmed.is_empty())
}

async fn resolve_region_for_bearer_or_keys(config: &BedrockConfig) -> String {
    if let Some(region) = config.effective_explicit_region() {
        return region;
    }
    if let Some(profile) = config.effective_profile() {
        let sdk = aws_config::defaults(BehaviorVersion::latest())
            .profile_name(profile)
            .load()
            .await;
        if let Some(region) = sdk.region() {
            return region.as_ref().to_string();
        }
    }
    DEFAULT_BEDROCK_REGION.to_string()
}

/// Resolves Bedrock credentials (Bearer API key, static IAM keys, or AWS SDK chain)
/// together with the active AWS region.
pub async fn resolve_region_and_credentials(
    config: &BedrockConfig,
) -> anyhow::Result<ResolvedBedrockAuth> {
    if let Some(token) = config.effective_bearer() {
        let region = resolve_region_for_bearer_or_keys(config).await;
        return Ok(ResolvedBedrockAuth::Bearer { token, region });
    }

    if let Some((ak, sk, session)) = config.effective_static_keys() {
        let region = resolve_region_for_bearer_or_keys(config).await;
        return Ok(ResolvedBedrockAuth::SigV4 {
            credentials: Credentials::new(ak, sk, session, None, "roder-bedrock-config"),
            region,
        });
    }

    let explicit_region = config.effective_explicit_region();
    let mut loader = aws_config::defaults(BehaviorVersion::latest());
    if let Some(profile) = config.effective_profile() {
        loader = loader.profile_name(profile);
    }
    if let Some(region) = explicit_region.as_deref() {
        loader = loader.region(RegionProviderChain::first_try(aws_config::Region::new(
            region.to_string(),
        )));
    }
    let sdk_config = loader.load().await;
    let region = explicit_region
        .or_else(|| sdk_config.region().map(|r| r.as_ref().to_string()))
        .unwrap_or_else(|| DEFAULT_BEDROCK_REGION.to_string());
    let provider = sdk_config.credentials_provider().ok_or_else(|| {
        anyhow::anyhow!(
            "Amazon Bedrock credentials not configured; set AWS_BEARER_TOKEN_BEDROCK, \
             AWS_ACCESS_KEY_ID + AWS_SECRET_ACCESS_KEY, or AWS_PROFILE"
        )
    })?;
    let credentials = provider.provide_credentials().await.map_err(|err| {
        anyhow::anyhow!(
            "failed to load AWS Bedrock credentials (set AWS_BEARER_TOKEN_BEDROCK, \
             AWS_ACCESS_KEY_ID + AWS_SECRET_ACCESS_KEY, or configure AWS_PROFILE): {err}"
        )
    })?;
    Ok(ResolvedBedrockAuth::SigV4 {
        credentials,
        region,
    })
}

/// Resolves the Bedrock Runtime base URL for the given config and region.
pub fn resolve_base_url(config: &BedrockConfig, region: &str) -> String {
    nonempty(config.base_url.as_deref())
        .map(str::to_string)
        .or_else(|| env_nonempty("BEDROCK_BASE_URL"))
        .or_else(|| env_nonempty("RODER_BEDROCK_BASE_URL"))
        .unwrap_or_else(|| format!("{BEDROCK_DEFAULT_BASE_PREFIX}{region}.amazonaws.com"))
}

/// Builds the full ConverseStream URL for `base_url` and `model_id`.
pub fn converse_stream_url(base_url: &str, model_id: &str) -> String {
    format!(
        "{}/model/{}/converse-stream",
        base_url.trim_end_matches('/'),
        urlencoding::encode(model_id)
    )
}

/// Applies an already-resolved [`ResolvedBedrockAuth`] to `headers`, signing fresh
/// SigV4 `Authorization` / `x-amz-*` headers on each call (safe across retries).
pub fn apply_resolved_auth(
    url: &str,
    auth: &ResolvedBedrockAuth,
    body: &[u8],
    headers: &mut HeaderMap,
) -> anyhow::Result<()> {
    match auth {
        ResolvedBedrockAuth::Bearer { token, .. } => {
            headers.insert(
                http::header::AUTHORIZATION,
                HeaderValue::from_str(&format!("Bearer {token}"))?,
            );
            Ok(())
        }
        ResolvedBedrockAuth::SigV4 {
            credentials,
            region,
        } => {
            headers.remove(http::header::AUTHORIZATION);
            headers.remove("x-amz-date");
            headers.remove("x-amz-security-token");
            headers.remove("x-amz-content-sha256");

            let identity: Identity = credentials.clone().into();
            let signing_settings = SigningSettings::default();
            let signing_params = v4::SigningParams::builder()
                .identity(&identity)
                .region(region)
                .name("bedrock")
                .time(SystemTime::now())
                .settings(signing_settings)
                .build()?
                .into();

            let header_pairs: Vec<(&str, &str)> = headers
                .iter()
                .filter_map(|(k, v)| v.to_str().ok().map(|s| (k.as_str(), s)))
                .collect();
            let signable = SignableRequest::new(
                "POST",
                url,
                header_pairs.into_iter(),
                SignableBody::Bytes(body),
            )?;
            let (instructions, _) = sign(signable, &signing_params)?.into_parts();
            for (k, v) in instructions.headers() {
                let name = HeaderName::from_bytes(k.as_bytes())?;
                let val = HeaderValue::from_str(v)?;
                headers.insert(name, val);
            }
            Ok(())
        }
    }
}

/// Resolves credentials and signs `headers` for one Bedrock ConverseStream POST request.
/// Returns `(resolved_region, secret_for_redaction)`.
pub async fn attach_bedrock_auth(
    url: &str,
    config: &BedrockConfig,
    body: &[u8],
    headers: &mut HeaderMap,
) -> anyhow::Result<(String, String)> {
    let auth = resolve_region_and_credentials(config).await?;
    apply_resolved_auth(url, &auth, body, headers)?;
    Ok((
        auth.region().to_string(),
        auth.secret_for_redaction().to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_debug_redacts_secrets() {
        let cfg = BedrockConfig {
            bearer_token: Some("secret-bearer-token".into()),
            access_key_id: Some("AKIATESTONLY".into()),
            secret_access_key: Some("super-secret-key".into()),
            session_token: Some("secret-session-token".into()),
            profile: Some("vex-dev".into()),
            region: Some("eu-central-1".into()),
            ..BedrockConfig::default()
        };
        let rendered = format!("{cfg:?}");
        assert!(rendered.contains("AKIATESTONLY"), "{rendered}");
        assert!(rendered.contains("<redacted>"), "{rendered}");
        assert!(!rendered.contains("secret-bearer-token"), "{rendered}");
        assert!(!rendered.contains("super-secret-key"), "{rendered}");
        assert!(!rendered.contains("secret-session-token"), "{rendered}");
    }

    #[test]
    fn resolves_base_url_with_region_and_encoding() {
        let cfg = BedrockConfig::default();
        let base = resolve_base_url(&cfg, "eu-central-1");
        assert_eq!(base, "https://bedrock-runtime.eu-central-1.amazonaws.com");
        assert_eq!(
            converse_stream_url(&base, "global.anthropic.claude-sonnet-4-5-20250929-v1:0"),
            "https://bedrock-runtime.eu-central-1.amazonaws.com/model/global.anthropic.claude-sonnet-4-5-20250929-v1%3A0/converse-stream"
        );
    }

    #[tokio::test]
    async fn attach_bedrock_auth_prefers_bearer_when_set() {
        let cfg = BedrockConfig {
            bearer_token: Some("tok-123".into()),
            region: Some("us-west-2".into()),
            ..BedrockConfig::default()
        };
        let mut headers = HeaderMap::new();
        headers.insert(
            http::header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        let (region, secret) = attach_bedrock_auth(
            "https://bedrock-runtime.us-west-2.amazonaws.com/model/m/converse-stream",
            &cfg,
            b"{}",
            &mut headers,
        )
        .await
        .unwrap();
        assert_eq!(region, "us-west-2");
        assert_eq!(secret, "tok-123");
        assert_eq!(
            headers
                .get(http::header::AUTHORIZATION)
                .unwrap()
                .to_str()
                .unwrap(),
            "Bearer tok-123"
        );
    }

    #[tokio::test]
    async fn attach_bedrock_auth_signs_sigv4_with_session_token() {
        let cfg = BedrockConfig {
            access_key_id: Some("AKIATESTONLY".into()),
            secret_access_key: Some("secret-only".into()),
            session_token: Some("session-tok".into()),
            region: Some("eu-central-1".into()),
            ..BedrockConfig::default()
        };
        let mut headers = HeaderMap::new();
        headers.insert(
            http::header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        let (region, secret) = attach_bedrock_auth(
            "https://bedrock-runtime.eu-central-1.amazonaws.com/model/m/converse-stream",
            &cfg,
            b"{}",
            &mut headers,
        )
        .await
        .unwrap();
        assert_eq!(region, "eu-central-1");
        assert_eq!(secret, "secret-only");
        let auth = headers
            .get(http::header::AUTHORIZATION)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(auth.starts_with("AWS4-HMAC-SHA256 Credential=AKIATESTONLY/"));
        assert!(auth.contains("/eu-central-1/bedrock/aws4_request"));
        assert_eq!(
            headers
                .get("x-amz-security-token")
                .unwrap()
                .to_str()
                .unwrap(),
            "session-tok"
        );
        assert!(headers.contains_key("x-amz-date"));
    }
}
