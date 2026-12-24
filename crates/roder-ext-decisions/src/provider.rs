use std::time::Duration;

use anyhow::Context as _;
use roder_api::decisions::{
    DecisionProvider, DecisionProviderDescriptor, DecisionRequest, DecisionResponse,
};
use roder_api::reliability::ReliabilityRequestPolicy;
use roder_http_kit::{HttpAuth, HttpRequestOptions, send_with_retry, shared_http_client};

use crate::wire;

pub const PROVIDER_ID: &str = "openrouter";
pub const DEFAULT_BASE_URL: &str = "https://openrouter.ai/api/v1";

const KEY_ENV_VARS: [&str; 2] = ["RODER_OPENROUTER_API_KEY", "OPENROUTER_API_KEY"];
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Default)]
pub struct DecisionsConfig {
    /// The OpenRouter key; the environment's when there is none.
    pub api_key: Option<String>,
    /// Another base URL than [`DEFAULT_BASE_URL`].
    pub base_url: Option<String>,
    /// How failed attempts are repeated.
    pub retry: ReliabilityRequestPolicy,
}

/// Decisions models at OpenRouter.
pub struct OpenRouterDecisions {
    config: DecisionsConfig,
}

impl OpenRouterDecisions {
    pub fn new(config: DecisionsConfig) -> Self {
        Self { config }
    }

    fn api_key(&self) -> anyhow::Result<String> {
        self.config
            .api_key
            .clone()
            .into_iter()
            .chain(
                KEY_ENV_VARS
                    .iter()
                    .filter_map(|name| std::env::var(name).ok()),
            )
            .map(|key| key.trim().to_string())
            .find(|key| !key.is_empty())
            .with_context(|| {
                format!(
                    "Decisions models need an OpenRouter key: set {}",
                    KEY_ENV_VARS[1]
                )
            })
    }
}

#[async_trait::async_trait]
impl DecisionProvider for OpenRouterDecisions {
    fn descriptor(&self) -> DecisionProviderDescriptor {
        DecisionProviderDescriptor {
            id: PROVIDER_ID.to_string(),
            name: "OpenRouter".to_string(),
        }
    }

    async fn decide(&self, request: DecisionRequest) -> anyhow::Result<DecisionResponse> {
        let body = wire::body(&request)?;
        let auth = HttpAuth::bearer(self.api_key()?);
        let base = self.config.base_url.as_deref().unwrap_or(DEFAULT_BASE_URL);
        let url = format!("{}/decisions", base.trim_end_matches('/'));
        let timeout = request.timeout.unwrap_or(DEFAULT_TIMEOUT);
        let options = HttpRequestOptions::new("OpenRouter", "decisions")
            .with_auth(&auth)
            .with_policy(Some(&self.config.retry));
        // The request's own timeout covers the body too, unlike the options'.
        let reply = send_with_retry(shared_http_client(), &options, |client| {
            client.post(&url).timeout(timeout).json(&body)
        })
        .await?
        .response
        .json()
        .await
        .context("OpenRouter sent a decisions reply that can't be read")?;
        Ok(wire::response(&request, reply))
    }
}
