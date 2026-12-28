use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use claude_code_sdk_rust::{
    ClaudeAgentClient, ClaudeAgentOptions, SpawnedStreamCleanup, StreamEvent, UserMessageInput,
};
use roder_api::catalog::{PROVIDER_CLAUDE_CODE, models_for_provider};
use roder_api::extension::InferenceEngineId;
use roder_api::inference::{
    AgentInferenceRequest, InferenceCapabilities, InferenceEngine, InferenceEventStream,
    InferenceProviderContext, InferenceProviderMetadata, InferenceTurnContext, ModelDescriptor,
    ProviderAuthType, ProviderTurnCleanup,
};
use roder_api::lifecycle::TurnCleanupOwnership;
use tokio::sync::mpsc;

use crate::options::build_options;

mod continuity;
mod failure;
mod hosted_results;
mod reconnect;
mod stream;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_continuity;
#[cfg(test)]
mod tests_usage;

use continuity::{SessionContinuity, plan_turn};
use stream::map_stream_events;

#[derive(Debug, Clone, Default)]
pub struct ClaudeCodeConfig {
    pub cli_path: Option<String>,
    pub permission_mode: Option<String>,
    pub setting_sources: Option<Vec<String>>,
    pub workspace: Option<PathBuf>,
    /// Reuse the persisted `claude` CLI session across turns (default: on) so
    /// the CLI keeps history server-side and auto-compacts it, and Roder only
    /// sends the new transcript tail each turn. Set to `Some(false)` to force
    /// the legacy behavior of replaying the full transcript every turn.
    pub reuse_cli_session: Option<bool>,
    /// Enable the Claude Code "Claude in Chrome" (CFC) browser integration so
    /// the model can drive the user's real browser through the CLI's
    /// `mcp__claude-in-chrome__*` tools.
    ///
    /// * `Some(true)` / `Some(false)` force the integration on or off.
    /// * `None` (default) auto-detects: it turns on when the local Claude Code
    ///   config shows the Chrome extension is paired/enabled, and otherwise
    ///   off. The `RODER_CLAUDE_CODE_ENABLE_CHROME` / `CLAUDE_CODE_ENABLE_CHROME`
    ///   environment variables override the auto-detection.
    ///
    /// When enabled the provider spawns `claude` with `CLAUDE_CODE_ENABLE_CFC=1`
    /// and blanks `ANTHROPIC_API_KEY` / `ANTHROPIC_AUTH_TOKEN` for that child so
    /// the CLI uses its claude.ai subscription auth — a prerequisite for the
    /// Chrome integration to connect (it is disabled under API-key auth).
    pub enable_claude_in_chrome: Option<bool>,
}

impl ClaudeCodeConfig {
    fn session_reuse_enabled(&self) -> bool {
        self.reuse_cli_session.unwrap_or(true)
    }
}

#[async_trait::async_trait]
pub trait ClaudeCodeRunner: Send + Sync {
    async fn stream(
        &self,
        options: ClaudeAgentOptions,
        content: UserMessageInput,
    ) -> anyhow::Result<mpsc::UnboundedReceiver<StreamEvent>>;

    /// Starts the stream together with an optional provider-owned cleanup
    /// acknowledgement. Test runners and SDK-independent implementations can
    /// keep implementing [`Self::stream`]; the default advertises no owned
    /// subprocess cleanup.
    async fn stream_with_cleanup(
        &self,
        options: ClaudeAgentOptions,
        content: UserMessageInput,
    ) -> anyhow::Result<ClaudeCodeStream> {
        Ok(ClaudeCodeStream {
            events: self.stream(options, content).await?,
            cleanup: None,
        })
    }
}

/// A Claude Code event receiver paired with an optional acknowledgement that
/// the provider-owned execution has completed cleanup.
pub struct ClaudeCodeStream {
    events: mpsc::UnboundedReceiver<StreamEvent>,
    cleanup: Option<Arc<dyn ProviderTurnCleanup>>,
}

#[derive(Debug, Default)]
pub struct SdkClaudeCodeRunner;

#[async_trait::async_trait]
impl ClaudeCodeRunner for SdkClaudeCodeRunner {
    async fn stream(
        &self,
        options: ClaudeAgentOptions,
        content: UserMessageInput,
    ) -> anyhow::Result<mpsc::UnboundedReceiver<StreamEvent>> {
        Ok(ClaudeAgentClient::spawn_stream_message(options, content))
    }

    async fn stream_with_cleanup(
        &self,
        mut options: ClaudeAgentOptions,
        content: UserMessageInput,
    ) -> anyhow::Result<ClaudeCodeStream> {
        let results = hosted_results::capture(&mut options);
        let stream = ClaudeAgentClient::spawn_stream_message_supervised(options, content);
        Ok(ClaudeCodeStream {
            events: hosted_results::merge(stream.events, results),
            cleanup: Some(Arc::new(SdkClaudeCodeCleanup {
                cleanup: stream.cleanup,
            })),
        })
    }
}

#[derive(Clone)]
struct SdkClaudeCodeCleanup {
    cleanup: SpawnedStreamCleanup,
}

#[async_trait::async_trait]
impl ProviderTurnCleanup for SdkClaudeCodeCleanup {
    fn ownership(&self) -> TurnCleanupOwnership {
        TurnCleanupOwnership::ProviderCleanupPending
    }

    async fn wait_for_cleanup(&self) -> anyhow::Result<()> {
        self.cleanup.wait_for_cleanup().await?;
        Ok(())
    }
}

pub struct ClaudeCodeEngine {
    config: ClaudeCodeConfig,
    runner: Arc<dyn ClaudeCodeRunner>,
    continuity: Arc<Mutex<SessionContinuity>>,
}

impl ClaudeCodeEngine {
    pub fn new(config: ClaudeCodeConfig) -> Self {
        Self::new_with_runner(config, Arc::new(SdkClaudeCodeRunner))
    }

    pub fn new_with_runner(config: ClaudeCodeConfig, runner: Arc<dyn ClaudeCodeRunner>) -> Self {
        Self {
            config,
            runner,
            continuity: Arc::new(Mutex::new(SessionContinuity::default())),
        }
    }

    fn auth_configured(&self) -> bool {
        self.config
            .cli_path
            .as_deref()
            .map(|value| !value.trim().is_empty())
            .unwrap_or_else(|| which::which("claude").is_ok())
    }
}

#[async_trait::async_trait]
impl InferenceEngine for ClaudeCodeEngine {
    fn id(&self) -> InferenceEngineId {
        PROVIDER_CLAUDE_CODE.to_string()
    }

    fn tool_result_image_input(&self, _model: &str) -> bool {
        true
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities {
            streaming: true,
            tool_calls: true,
            parallel_tool_calls: false,
            reasoning_summaries: true,
            structured_output: false,
            image_input: true,
            prompt_cache: false,
            provider_metadata: true,
            tool_search: false,
        }
    }

    fn metadata(&self) -> InferenceProviderMetadata {
        InferenceProviderMetadata {
            name: "Claude Code".to_string(),
            description: Some("Local Claude Code CLI harness via claude-agent-sdk".to_string()),
            auth_type: ProviderAuthType::None,
            auth_label: Some("Authenticated local Claude Code CLI".to_string()),
            auth_configured: Some(self.auth_configured()),
            recommended: true,
            sort_order: 19,
        }
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(models_for_provider(PROVIDER_CLAUDE_CODE, false))
    }

    async fn stream_turn(
        &self,
        ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        validate_request(&request)?;
        let current_dir = std::env::current_dir().ok();
        let cwd = request
            .runtime
            .workspace
            .as_deref()
            .or(self.config.workspace.as_deref())
            .or(current_dir.as_deref());
        let plan = plan_turn(
            self.config.session_reuse_enabled(),
            &self.continuity,
            &request,
        );
        let options = build_options(
            &self.config,
            &request,
            ctx.tool_executor.clone(),
            cwd,
            plan.resume_session_id.as_deref(),
        )?;
        let mut reconnect = reconnect::Reconnect::new(
            self.runner.clone(),
            options,
            ctx.tool_executor,
            self.config.session_reuse_enabled(),
        );
        let events = reconnect.start(plan.content).await?;
        Ok(Box::pin(map_stream_events(
            events,
            reconnect,
            Arc::clone(&self.continuity),
            plan.synced,
        )))
    }
}

fn validate_request(request: &AgentInferenceRequest) -> anyhow::Result<()> {
    if request.output.response_format.is_some() {
        anyhow::bail!("Claude Code provider does not support structured response_format yet");
    }
    Ok(())
}
