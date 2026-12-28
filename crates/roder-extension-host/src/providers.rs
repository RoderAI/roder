use std::sync::Arc;

use futures::stream;
use roder_api::catalog::{
    PROVIDER_ANTHROPIC, PROVIDER_BEDROCK, PROVIDER_CODEX, PROVIDER_CURSOR, PROVIDER_DEEPSEEK,
    PROVIDER_FIREWORKS, PROVIDER_GEMINI, PROVIDER_HOPPER, PROVIDER_KIMI_CODE, PROVIDER_MOCK,
    PROVIDER_OPENAI, PROVIDER_OPENCODE, PROVIDER_OPENCODE_GO, PROVIDER_OPENROUTER,
    PROVIDER_RODER_CLOUD, PROVIDER_SUPERGROK, PROVIDER_SYNTHETIC, PROVIDER_VERTEX, PROVIDER_XAI,
    PROVIDER_XIAOMI_MIMO, PROVIDER_XIAOMI_MIMO_TOKEN_PLAN, models_for_provider,
};
use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};
use roder_api::inference::{
    AgentInferenceRequest, CompletionMetadata, InferenceCapabilities, InferenceEngine,
    InferenceEvent, InferenceEventStream, InferenceProviderContext, InferenceProviderMetadata,
    InferenceTurnContext, MessageDelta, ModelDescriptor, ProviderAuthType, ToolCallCompleted,
};
#[cfg(feature = "anthropic")]
use roder_ext_anthropic::AnthropicExtension;
#[cfg(feature = "bedrock")]
use roder_ext_bedrock::{BedrockConfig, BedrockExtension};
#[cfg(feature = "claude-code")]
use roder_ext_claude_code::{ClaudeCodeConfig, ClaudeCodeExtension};
#[cfg(feature = "cursor")]
use roder_ext_cursor::{CursorConfig, CursorExtension};
#[cfg(feature = "decisions")]
use roder_ext_decisions::{DecisionsConfig, DecisionsExtension};
#[cfg(feature = "deepseek")]
use roder_ext_deepseek::{DeepSeekConfig, DeepSeekExtension};
#[cfg(feature = "fireworks")]
use roder_ext_fireworks::{FireworksConfig, FireworksExtension};
#[cfg(feature = "gemini")]
use roder_ext_gemini::GeminiExtension;
#[cfg(feature = "hopper")]
use roder_ext_hopper::{HopperConfig, HopperExtension};
use roder_ext_inference_router::{
    LOCAL_INFERENCE_ROUTER_ID, LocalInferenceRouterConfig, LocalInferenceRouterExtension,
};
#[cfg(feature = "kimi-code")]
use roder_ext_kimi_code::{KimiCodeConfig, KimiCodeExtension};
use roder_ext_openai_responses::{OpenAiResponsesEngine, OpenAiResponsesExtension};
#[cfg(feature = "opencode")]
use roder_ext_opencode::{OpenCodeConfig, OpenCodeExtension};
#[cfg(feature = "openrouter")]
use roder_ext_openrouter::{OpenRouterConfig, OpenRouterExtension};
#[cfg(feature = "roder-cloud")]
use roder_ext_roder_cloud::{RoderCloudConfig, RoderCloudExtension};
#[cfg(feature = "synthetic")]
use roder_ext_synthetic::{SyntheticConfig, SyntheticExtension};
#[cfg(feature = "vertex")]
use roder_ext_vertex::{VertexConfig, VertexExtension};
#[cfg(feature = "xai")]
use roder_ext_xai::{XaiConfig, XaiExtension};
#[cfg(feature = "xiaomi-mimo")]
use roder_ext_xiaomi_mimo::{XiaomiMimoConfig, XiaomiMimoExtension};
use semver::Version;

use crate::codex_oauth::CodexOAuthInferenceEngine;
use crate::config::{DefaultRegistryConfig, InferenceProviderSelection};
use crate::custom_chat_provider;

pub(crate) fn install_base_providers(builder: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
    builder.install(FakeProviderExtension)?;
    builder.install(CodexOAuthProviderExtension)?;
    Ok(())
}

pub(crate) fn install_inference_providers(
    builder: &mut ExtensionRegistryBuilder,
    config: &DefaultRegistryConfig,
) -> anyhow::Result<()> {
    let declared =
        |provider: InferenceProviderSelection| config.inference_providers.contains(&provider);
    if declared(InferenceProviderSelection::OpenAi) {
        builder.install(
            OpenAiResponsesExtension::new(config.openai_api_key.clone())
                .with_service_tier(config.openai_service_tier.clone()),
        )?;
    }
    #[cfg(feature = "anthropic")]
    if declared(InferenceProviderSelection::Anthropic) {
        builder.install(AnthropicExtension::new(config.anthropic_api_key.clone()))?;
    }
    #[cfg(feature = "claude-code")]
    builder.install(ClaudeCodeExtension::new(ClaudeCodeConfig {
        cli_path: config.claude_code_cli_path.clone(),
        permission_mode: config.claude_code_permission_mode.clone(),
        setting_sources: config.claude_code_setting_sources.clone(),
        workspace: config.workspace.clone(),
        // Resume the CLI session across turns by default so the `claude`
        // process keeps history server-side and auto-compacts it instead of
        // Roder replaying the full transcript every turn.
        reuse_cli_session: None,
        // Auto-detect the local "Claude in Chrome" setup (overridable via the
        // RODER_CLAUDE_CODE_ENABLE_CHROME / CLAUDE_CODE_ENABLE_CHROME env vars).
        enable_claude_in_chrome: None,
    }))?;
    #[cfg(feature = "gemini")]
    if declared(InferenceProviderSelection::Gemini) {
        builder.install(
            GeminiExtension::new(config.gemini_api_key.clone())
                .with_key_lookup(Arc::new(|| roder_config::provider_api_key("gemini"))),
        )?;
    }
    #[cfg(feature = "vertex")]
    if declared(InferenceProviderSelection::Vertex) {
        builder.install(VertexExtension::new(VertexConfig {
            credentials_path: config.vertex_credentials_path.clone(),
            credentials_json: config.vertex_credentials_json.clone(),
            project: config.vertex_project.clone(),
            location: config.vertex_location.clone(),
        }))?;
    }
    #[cfg(feature = "bedrock")]
    if declared(InferenceProviderSelection::Bedrock) {
        builder.install(BedrockExtension::new(BedrockConfig {
            bearer_token: config.bedrock_bearer_token.clone(),
            access_key_id: config.bedrock_access_key_id.clone(),
            secret_access_key: config.bedrock_secret_access_key.clone(),
            session_token: config.bedrock_session_token.clone(),
            profile: config.bedrock_profile.clone(),
            region: config.bedrock_region.clone(),
            base_url: config.bedrock_base_url.clone(),
            force_http1: config.bedrock_force_http1,
        }))?;
    }
    #[cfg(feature = "xai")]
    builder.install(XaiExtension::new(
        declared(InferenceProviderSelection::Xai).then(|| XaiConfig {
            api_key: config.xai_api_key.clone(),
            base_url: config.xai_base_url.clone(),
        }),
    ))?;
    #[cfg(feature = "opencode")]
    builder.install(OpenCodeExtension::new_with_go(
        OpenCodeConfig {
            api_key: config.opencode_api_key.clone(),
            base_url: config.opencode_base_url.clone(),
            project_id: config.opencode_project_id.clone(),
        },
        OpenCodeConfig {
            api_key: config.opencode_go_api_key.clone(),
            base_url: config.opencode_go_base_url.clone(),
            project_id: config.opencode_go_project_id.clone(),
        },
    ))?;
    #[cfg(feature = "decisions")]
    builder.install(DecisionsExtension::new(DecisionsConfig {
        api_key: config.openrouter_api_key.clone(),
        base_url: config.openrouter_base_url.clone(),
        ..DecisionsConfig::default()
    }))?;
    #[cfg(feature = "openrouter")]
    builder.install(OpenRouterExtension::new(OpenRouterConfig {
        api_key: config.openrouter_api_key.clone(),
        base_url: config.openrouter_base_url.clone(),
        http_referer: config.openrouter_http_referer.clone(),
        app_title: config.openrouter_app_title.clone(),
        routing: config.openrouter_routing.clone(),
    }))?;
    #[cfg(feature = "fireworks")]
    builder.install(FireworksExtension::new(FireworksConfig {
        api_key: config.fireworks_api_key.clone(),
        base_url: config.fireworks_base_url.clone(),
    }))?;
    #[cfg(feature = "roder-cloud")]
    builder.install(RoderCloudExtension::new(RoderCloudConfig {
        api_key: config.roder_cloud_api_key.clone(),
        base_url: config.roder_cloud_base_url.clone(),
        web_url: config.roder_cloud_web_url.clone(),
    }))?;
    #[cfg(feature = "cursor")]
    builder.install(CursorExtension::new(CursorConfig {
        api_key: config.cursor_api_key.clone(),
        access_token: config.cursor_access_token.clone(),
        agent_service_url: config.cursor_agent_service_url.clone(),
        backend_base_url: config.cursor_backend_base_url.clone(),
        workspace: config.workspace.clone(),
    }))?;
    #[cfg(feature = "xiaomi-mimo")]
    builder.install(XiaomiMimoExtension::new(XiaomiMimoConfig {
        api_key: config.xiaomi_mimo_api_key.clone(),
        base_url: config.xiaomi_mimo_base_url.clone(),
        token_plan_api_key: config.xiaomi_mimo_token_plan_api_key.clone(),
        token_plan_base_url: config.xiaomi_mimo_token_plan_base_url.clone(),
    }))?;
    #[cfg(feature = "kimi-code")]
    builder.install(KimiCodeExtension::new(KimiCodeConfig {
        api_key: config.kimi_code_api_key.clone(),
        base_url: config.kimi_code_base_url.clone(),
    }))?;
    #[cfg(feature = "synthetic")]
    builder.install(SyntheticExtension::new(SyntheticConfig {
        api_key: config.synthetic_api_key.clone(),
        base_url: config.synthetic_base_url.clone(),
    }))?;
    #[cfg(feature = "deepseek")]
    builder.install(DeepSeekExtension::new(DeepSeekConfig {
        api_key: config.deepseek_api_key.clone(),
        base_url: config.deepseek_base_url.clone(),
    }))?;
    #[cfg(feature = "hopper")]
    builder.install(HopperExtension::new(HopperConfig {
        api_key: config.hopper_api_key.clone(),
        base_url: config.hopper_base_url.clone(),
    }))?;
    for provider in &config.custom_inference_providers {
        if known_provider_id(&provider.id) {
            continue;
        }
        let name = provider.name.clone().unwrap_or_else(|| provider.id.clone());
        match provider.protocol {
            roder_config::CustomProviderProtocol::Responses => {
                builder.inference_engine(Arc::new(OpenAiResponsesEngine::new_custom_provider(
                    provider.api_key.clone(),
                    provider.id.clone(),
                    name,
                    provider.base_url.clone(),
                    provider.capabilities,
                )));
            }
            roder_config::CustomProviderProtocol::ChatCompletions => {
                builder.inference_engine(Arc::new(custom_chat_provider::CustomChatProvider {
                    id: provider.id.clone(),
                    name,
                    api_key: provider.api_key.clone(),
                    base_url: provider.base_url.clone(),
                    models: provider.models.clone(),
                    context_window: provider.context_window,
                    tool_allowlist: provider.tool_allowlist.clone(),
                }));
            }
        }
    }
    builder.install(LocalInferenceRouterExtension::new(
        local_inference_router_config(config.inference_router.clone())?,
    ))?;
    Ok(())
}

pub(crate) fn local_inference_router_config(
    config: Option<roder_config::InferenceRouterConfig>,
) -> anyhow::Result<LocalInferenceRouterConfig> {
    let Some(config) = config else {
        return Ok(LocalInferenceRouterConfig::default());
    };
    if !config.enabled {
        return Ok(LocalInferenceRouterConfig::default());
    }
    if config.router.as_deref().map(str::trim) != Some(LOCAL_INFERENCE_ROUTER_ID) {
        return Ok(LocalInferenceRouterConfig::default());
    }
    LocalInferenceRouterConfig::from_router_parts(
        config.enabled,
        config
            .profile
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string),
        config.baseline_provider,
        config.baseline_model,
        config.extension,
    )
}

fn known_provider_id(id: &str) -> bool {
    matches!(
        id,
        PROVIDER_MOCK
            | PROVIDER_OPENAI
            | PROVIDER_CODEX
            | PROVIDER_ANTHROPIC
            | PROVIDER_GEMINI
            | PROVIDER_VERTEX
            | PROVIDER_BEDROCK
            | PROVIDER_XAI
            | PROVIDER_SUPERGROK
            | PROVIDER_OPENCODE
            | PROVIDER_OPENCODE_GO
            | PROVIDER_OPENROUTER
            | PROVIDER_FIREWORKS
            | PROVIDER_RODER_CLOUD
            | PROVIDER_CURSOR
            | PROVIDER_XIAOMI_MIMO
            | PROVIDER_XIAOMI_MIMO_TOKEN_PLAN
            | PROVIDER_KIMI_CODE
            | PROVIDER_SYNTHETIC
            | PROVIDER_DEEPSEEK
            | PROVIDER_HOPPER
    )
}

struct FakeProviderExtension;

impl RoderExtension for FakeProviderExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: "roder-ext-mock-provider".to_string(),
            name: "Mock Provider".to_string(),
            version: Version::new(0, 1, 0),
            api_version: "0.1.0".to_string(),
            description: Some(
                "Deterministic local provider for tests and offline development".to_string(),
            ),
            provides: vec![ProvidedService::InferenceEngine(PROVIDER_MOCK.to_string())],
            required_capabilities: vec![],
        }
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.inference_engine(Arc::new(FakeInferenceEngine));
        Ok(())
    }
}

struct CodexOAuthProviderExtension;

impl RoderExtension for CodexOAuthProviderExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: "roder-ext-codex-oauth-provider".to_string(),
            name: "Codex OAuth Provider".to_string(),
            version: Version::new(0, 1, 0),
            api_version: "0.1.0".to_string(),
            description: Some("Codex provider backed by ChatGPT OAuth".to_string()),
            provides: vec![ProvidedService::InferenceEngine(PROVIDER_CODEX.to_string())],
            required_capabilities: vec![],
        }
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.inference_engine(Arc::new(CodexOAuthInferenceEngine));
        Ok(())
    }
}

struct FakeInferenceEngine;

#[async_trait::async_trait]
impl InferenceEngine for FakeInferenceEngine {
    fn id(&self) -> roder_api::extension::InferenceEngineId {
        PROVIDER_MOCK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::text_only()
    }

    fn metadata(&self) -> InferenceProviderMetadata {
        InferenceProviderMetadata {
            name: "Mock".to_string(),
            description: Some("Local deterministic provider for tests".to_string()),
            auth_type: ProviderAuthType::None,
            auth_label: None,
            auth_configured: Some(true),
            recommended: false,
            sort_order: 1_000,
        }
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(models_for_provider(PROVIDER_MOCK, true))
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        // Optional latency lets clients exercise interruption and queued turns
        // against this local test provider without a network dependency.
        if let Some(ms) = std::env::var("RODER_MOCK_RESPONSE_DELAY_MS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
        {
            tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
        }
        // Demo/regression hook: when a user message contains the sentinel and the
        // survey has not been answered yet, drive the interactive
        // `request_user_input` tool so the TUI selection dialog can be exercised
        // end to end with the local mock provider.
        if mock_should_request_user_input(&request) {
            return Ok(Box::pin(stream::iter(vec![Ok(
                InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                    id: "mock-user-input".to_string(),
                    name: "request_user_input".to_string(),
                    arguments: serde_json::json!({
                        "questions": [{
                            "header": "Failing e2e test before release",
                            "id": "release",
                            "question": "How do you want to handle the failing e2e test before releasing?",
                            "options": [
                                { "label": "fix-first", "description": "Fix the api_key assertion before cutting the release." },
                                { "label": "ship-anyway", "description": "Release now and fix the test in a follow-up." },
                                { "label": "hold", "description": "Hold the release until we investigate further." }
                            ]
                        }]
                    })
                    .to_string(),
                }),
            ), Ok(InferenceEvent::Completed(CompletionMetadata { stop_reason: Some("tool_calls".into()), provider_response_id: None }))])));
        }
        Ok(Box::pin(stream::iter(vec![
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: "hello".to_string(),
                phase: None,
            })),
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: " from".to_string(),
                phase: None,
            })),
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: " roder".to_string(),
                phase: None,
            })),
            Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("stop".to_string()),
                provider_response_id: None,
            })),
        ])))
    }
}

fn mock_should_request_user_input(request: &AgentInferenceRequest) -> bool {
    use roder_api::transcript::TranscriptItem;
    let asked = request.transcript.iter().any(|item| {
        matches!(
            item,
            TranscriptItem::UserMessage(message)
                if message.text.contains("FAKE_REQUEST_USER_INPUT")
        )
    });
    let answered = request.transcript.iter().any(|item| {
        matches!(
            item,
            TranscriptItem::ToolResult(result)
                if result.name.as_deref() == Some("request_user_input")
        )
    });
    asked && !answered
}
