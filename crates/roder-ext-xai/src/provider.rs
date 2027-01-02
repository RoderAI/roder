use roder_api::catalog::{PROVIDER_SUPERGROK, models_for_provider};
use roder_api::extension::InferenceEngineId;
use roder_api::inference::{
    AgentInferenceRequest, InferenceCapabilities, InferenceEngine, InferenceEventStream,
    InferenceProviderContext, InferenceProviderMetadata, InferenceTurnContext, ModelDescriptor,
    ProviderAuthType,
};
use roder_api::provider_error::ProviderFailure;
use roder_ext_openai_responses::{OpenAiResponsesEngine, forwards_tool_result_images};

const DEFAULT_XAI_BASE_URL: &str = "https://api.x.ai/v1";

pub struct SuperGrokEngine;

#[async_trait::async_trait]
impl InferenceEngine for SuperGrokEngine {
    fn id(&self) -> InferenceEngineId {
        PROVIDER_SUPERGROK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities {
            streaming: true,
            tool_calls: true,
            parallel_tool_calls: true,
            reasoning_summaries: true,
            structured_output: true,
            image_input: true,
            prompt_cache: true,
            provider_metadata: true,
            tool_search: false,
        }
    }

    /// The Responses engine this one delegates to decides, model by model.
    fn tool_result_image_input(&self, model: &str) -> bool {
        forwards_tool_result_images(PROVIDER_SUPERGROK, model)
    }

    fn metadata(&self) -> InferenceProviderMetadata {
        InferenceProviderMetadata {
            name: "Grok Build".to_string(),
            description: Some(
                "Grok models with your xAI account (SuperGrok or X Premium+)".to_string(),
            ),
            auth_type: ProviderAuthType::OAuth,
            auth_label: Some("xAI account".to_string()),
            auth_configured: None,
            recommended: false,
            sort_order: 55,
        }
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        // The curated catalog is the whole list. Do not touch the OAuth token
        // here: refreshing an expired one costs network round trips per call.
        Ok(models_for_provider(PROVIDER_SUPERGROK, false))
    }

    async fn stream_turn(
        &self,
        ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let token = roder_supergrok_auth::access_token().await?;
        let retry_ctx = InferenceTurnContext {
            tool_executor: ctx.tool_executor.clone(),
            ..ctx
        };
        let error = match responses(&token).stream_turn(ctx, request.clone()).await {
            Err(error) if token_rejected(&error) => error,
            result => return result,
        };
        // xAI can end a session before the expiry it gave us.
        match roder_supergrok_auth::replace_rejected(&token).await? {
            Some(token) => responses(&token).stream_turn(retry_ctx, request).await,
            None => Err(error.context(format!(
                "xAI rejected the Grok Build sign-in; run `{}`",
                roder_api::cli_identity::auth_login_command(PROVIDER_SUPERGROK)
            ))),
        }
    }
}

fn responses(access_token: &str) -> OpenAiResponsesEngine {
    OpenAiResponsesEngine::new_with_config(
        Some(access_token.to_string()),
        PROVIDER_SUPERGROK,
        DEFAULT_XAI_BASE_URL,
        Vec::new(),
    )
}

/// xAI answers a bad token with 403 and this code. Its other 403s are about
/// the plan, which a new token does not change.
fn token_rejected(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<ProviderFailure>()
        .is_some_and(|failure| match failure.status {
            Some(401) => true,
            Some(403) => failure.message.contains("unauthenticated:bad-credentials"),
            _ => false,
        })
}

#[cfg(test)]
mod tests {
    use roder_api::provider_error::ProviderFailureKind;

    use super::*;

    #[tokio::test]
    async fn supergrok_lists_grok_models_without_auth() {
        let engine = SuperGrokEngine;

        let models = engine
            .list_models(InferenceProviderContext {
                provider_id: PROVIDER_SUPERGROK,
            })
            .await
            .unwrap();

        let ids = models
            .iter()
            .map(|model| model.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(ids, vec!["grok-4.7", "grok-4.6", "grok-composer-2.5-fast"]);

        let grok46 = models.iter().find(|model| model.id == "grok-4.6").unwrap();
        assert_eq!(grok46.name, "Grok 4.6");
        assert_eq!(grok46.context_window, Some(500_000));

        let composer = models
            .iter()
            .find(|model| model.id == "grok-composer-2.5-fast")
            .unwrap();
        assert_eq!(composer.name, "Grok Composer 2.5 Fast");
        assert_eq!(composer.context_window, Some(200_000));
    }

    #[test]
    fn only_rejected_tokens_are_replaced() {
        let rejected = |status, body: &str| {
            let mut failure = ProviderFailure::new(ProviderFailureKind::Authentication, body);
            failure.status = Some(status);
            token_rejected(&anyhow::Error::new(failure).context("xAI Responses error"))
        };
        assert!(rejected(401, "expired"));
        assert!(rejected(
            403,
            r#"{"code":"unauthenticated:bad-credentials"}"#
        ));
        assert!(!rejected(403, "your plan does not include this model"));
        assert!(!token_rejected(&anyhow::anyhow!("offline")));
    }

    #[test]
    fn supergrok_tool_result_images_follow_the_model_catalog() {
        let engine = SuperGrokEngine;
        assert!(engine.tool_result_image_input("grok-4.6"));
        assert!(!engine.tool_result_image_input("grok-composer-2.5-fast"));
    }

    #[test]
    fn supergrok_tools_use_openai_responses_provider_contract() {
        let engine = SuperGrokEngine;

        assert!(engine.capabilities().tool_calls);
        assert!(engine.capabilities().parallel_tool_calls);
    }

    #[test]
    fn profile_supergrok_uses_openai_responses_profile_contract() {
        let engine = SuperGrokEngine;
        let capabilities = engine.capabilities();

        assert!(capabilities.tool_calls);
        assert!(capabilities.parallel_tool_calls);
        assert!(capabilities.reasoning_summaries);
        assert!(capabilities.prompt_cache);
    }

    #[test]
    fn retry_supergrok_delegates_to_openai_responses_transport() {
        let engine = SuperGrokEngine;

        assert!(engine.capabilities().streaming);
        assert!(engine.capabilities().provider_metadata);
    }
}
