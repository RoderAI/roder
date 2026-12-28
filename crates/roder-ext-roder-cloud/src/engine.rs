//! Roder Cloud inference: the shared Responses engine, pointed at roder.cloud.

use std::sync::Arc;

use roder_api::catalog::{PROVIDER_RODER_CLOUD, REASONING_NONE};
use roder_api::extension::InferenceEngineId;
use roder_api::inference::{
    AgentInferenceRequest, HostedWebSearchMode, InferenceCapabilities, InferenceEngine,
    InferenceEventStream, InferenceProviderContext, InferenceProviderMetadata,
    InferenceTurnContext, ModelDescriptor, ProviderAuthType,
};
use roder_ext_openai_responses::{
    OpenAiResponsesEngine, ResponsesDialect, discover_models_for_provider, lazy_cached_models,
    save_cached_models,
};
use serde_json::{Value, json};

use crate::auth::{DEFAULT_WEB_URL, trimmed};

/// Resolves the current API key. It runs per call, so signing in and out take
/// effect without a restart.
pub type KeySource = Arc<dyn Fn() -> Option<String> + Send + Sync>;

pub struct RoderCloudEngine {
    base_url: String,
    web_url: String,
    key: KeySource,
}

impl RoderCloudEngine {
    pub fn new(key: KeySource, base_url: Option<String>, web_url: Option<String>) -> Self {
        let web_url = trimmed(web_url).unwrap_or_else(|| DEFAULT_WEB_URL.to_string());
        Self {
            base_url: trimmed(base_url).unwrap_or_else(|| format!("{web_url}/v1")),
            web_url,
            key,
        }
    }

    fn inner(&self, key: Option<String>) -> OpenAiResponsesEngine {
        OpenAiResponsesEngine::new_with_config(
            key,
            PROVIDER_RODER_CLOUD,
            self.base_url.clone(),
            Vec::new(),
        )
        .with_dialect(Arc::new(RoderCloudDialect {
            web_url: self.web_url.clone(),
        }))
    }
}

/// Fetch the models on sale and cache them, so that the model list is ready
/// right after a sign-in.
pub async fn refresh_models(base_url: &str) -> anyhow::Result<Vec<ModelDescriptor>> {
    let models = discover_models_for_provider(PROVIDER_RODER_CLOUD, base_url, None).await?;
    save_cached_models(PROVIDER_RODER_CLOUD, base_url, &models)?;
    Ok(models)
}

#[derive(Debug)]
struct RoderCloudDialect {
    web_url: String,
}

impl ResponsesDialect for RoderCloudDialect {
    fn name(&self) -> &'static str {
        PROVIDER_RODER_CLOUD
    }

    fn default_display_name(&self) -> &'static str {
        "Roder Cloud"
    }

    fn api_key_env(&self, _provider_id: &str) -> Option<&'static str> {
        Some("RODER_CLOUD_API_KEY")
    }

    /// Models that do not list reasoning efforts get no reasoning fields, as
    /// some providers refuse them.
    fn apply_reasoning(&self, request: &AgentInferenceRequest, body: &mut Value) {
        let level = request.reasoning.level.as_deref();
        if let Some(level) = level.filter(|level| *level != REASONING_NONE) {
            body["reasoning"] = json!({ "effort": level, "summary": "auto" });
            body["include"] = json!(["reasoning.encrypted_content"]);
        }
    }

    /// Roder Cloud charges for the speed that ran, and refuses one a model lacks.
    fn supports_request_service_tier(&self) -> bool {
        true
    }

    fn supports_context_management(&self) -> bool {
        false
    }

    fn apply_prompt_cache(
        &self,
        request: &AgentInferenceRequest,
        thread_id: Option<&str>,
        body: &mut Value,
    ) {
        let key = request.runtime.prompt_cache_key.as_deref();
        if let Some(key) = key.or(thread_id).filter(|key| !key.is_empty()) {
            body["prompt_cache_key"] = json!(key);
        }
    }

    fn replays_raw_assistant_messages(&self) -> bool {
        true
    }

    fn normalizes_foreign_output(&self) -> bool {
        true
    }

    fn contextualize_transport_error(&self, err: anyhow::Error) -> anyhow::Error {
        let text = err.to_string();
        if text.contains("insufficient_credit") {
            err.context(format!(
                "Not enough Roder Cloud credit. Add some at {}/inference",
                self.web_url
            ))
        } else if text.contains("invalid_api_key") {
            err.context(format!(
                "Roder Cloud sign-in is no longer valid (invalid_api_key). Run `{}`",
                roder_api::cli_identity::auth_login_command(PROVIDER_RODER_CLOUD)
            ))
        } else {
            err.context("Roder Cloud error")
        }
    }
}

#[async_trait::async_trait]
impl InferenceEngine for RoderCloudEngine {
    fn id(&self) -> InferenceEngineId {
        PROVIDER_RODER_CLOUD.to_string()
    }

    fn tool_result_image_input(&self, _model: &str) -> bool {
        true
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities {
            tool_search: false,
            ..self.inner(None).capabilities()
        }
    }

    fn metadata(&self) -> InferenceProviderMetadata {
        InferenceProviderMetadata {
            name: "Roder Cloud".to_string(),
            description: Some("Models paid with Roder Cloud credit".to_string()),
            auth_type: ProviderAuthType::OAuth,
            auth_label: Some("Roder Cloud account".to_string()),
            auth_configured: Some((self.key)().is_some()),
            recommended: true,
            sort_order: 19,
        }
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        let base_url = self.base_url.clone();
        let refresh = async move {
            discover_models_for_provider(PROVIDER_RODER_CLOUD, &base_url, None).await
        };
        let signed_in = (self.key)().is_some();
        let models = lazy_cached_models(PROVIDER_RODER_CLOUD, &self.base_url, signed_in, refresh);
        Ok(models.unwrap_or_default())
    }

    async fn stream_turn(
        &self,
        ctx: InferenceTurnContext<'_>,
        mut request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let key = (self.key)();
        anyhow::ensure!(
            key.is_some(),
            "Sign in to Roder Cloud with `{}` or set RODER_CLOUD_API_KEY",
            roder_api::cli_identity::auth_login_command(PROVIDER_RODER_CLOUD)
        );
        // Roder Cloud has no search of its own. Roder's web search tools still work.
        request.runtime.hosted_web_search.mode = HostedWebSearchMode::Disabled;
        self.inner(key).stream_turn(ctx, request).await
    }
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
