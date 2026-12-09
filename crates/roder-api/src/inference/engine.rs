use serde::{Deserialize, Serialize};

use super::events::{InferenceEventStream, ToolCallCompleted};
use super::request::{AgentInferenceRequest, InferenceProviderMetadata};
use crate::extension::InferenceEngineId;
use crate::lifecycle::TurnCleanupOwnership;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InferenceCapabilities {
    pub streaming: bool,
    pub tool_calls: bool,
    pub parallel_tool_calls: bool,
    pub reasoning_summaries: bool,
    pub structured_output: bool,
    pub image_input: bool,
    pub prompt_cache: bool,
    pub provider_metadata: bool,
    pub tool_search: bool,
}

impl InferenceCapabilities {
    pub fn text_only() -> Self {
        Self {
            streaming: true,
            tool_calls: false,
            parallel_tool_calls: false,
            reasoning_summaries: false,
            structured_output: false,
            image_input: false,
            prompt_cache: false,
            provider_metadata: false,
            tool_search: false,
        }
    }

    pub fn coding_agent_default() -> Self {
        Self {
            streaming: true,
            tool_calls: true,
            parallel_tool_calls: true,
            reasoning_summaries: false,
            structured_output: false,
            image_input: false,
            prompt_cache: false,
            provider_metadata: true,
            tool_search: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelDescriptor {
    pub id: String,
    pub name: String,
    pub context_window: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_reasoning: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supported_reasoning: Vec<ReasoningEffortDescriptor>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReasoningEffortDescriptor {
    pub effort: String,
    pub description: String,
}

pub struct InferenceProviderContext<'a> {
    pub provider_id: &'a str,
}

pub struct InferenceTurnContext<'a> {
    pub thread_id: &'a str,
    pub turn_id: &'a str,
    /// Optional callback that executes a single tool call through Roder's tool
    /// registry and policy, returning its result. Provided by the runtime for
    /// providers that drive their own in-stream agent loop (e.g. the Cursor
    /// bidi agent-runtime client, which must execute read/write/shell exec
    /// requests mid-stream rather than ending the turn). Most providers ignore
    /// it and surface tool calls as `ToolCallCompleted` events instead.
    pub tool_executor: Option<std::sync::Arc<dyn TurnToolExecutor>>,
}

/// Result of executing one tool call via [`TurnToolExecutor`].
#[derive(Debug, Clone)]
pub struct TurnToolOutcome {
    /// Structured, policy-approved tool output for provider-native wire replies.
    pub data: serde_json::Value,
    pub result: String,
    pub is_error: bool,
}

/// Executes a single tool call through the runtime's registry + policy.
/// Implemented by the runtime; used by providers that run their own in-stream
/// agent loop.
#[async_trait::async_trait]
pub trait TurnToolExecutor: Send + Sync {
    async fn execute(&self, call: ToolCallCompleted) -> anyhow::Result<TurnToolOutcome>;

    /// Registers provider-owned cleanup for the current turn. Most providers
    /// do not own a local child process and therefore never call this. The
    /// runtime uses a registered handle only after interrupting the turn, when
    /// it can distinguish its own task ending from provider cleanup being
    /// acknowledged.
    fn register_provider_cleanup(&self, _cleanup: std::sync::Arc<dyn ProviderTurnCleanup>) {}
}

/// A provider-owned cleanup acknowledgement for one turn. Implementations must
/// not expose OS handles or command lines through this public boundary.
#[async_trait::async_trait]
pub trait ProviderTurnCleanup: Send + Sync {
    /// Returns the conservative ownership state before cleanup completes.
    fn ownership(&self) -> TurnCleanupOwnership;

    /// Resolves only after the provider has completed its owned cleanup path.
    async fn wait_for_cleanup(&self) -> anyhow::Result<()>;
}

#[async_trait::async_trait]
pub trait InferenceEngine: Send + Sync + 'static {
    fn id(&self) -> InferenceEngineId;
    fn capabilities(&self) -> InferenceCapabilities;

    fn metadata(&self) -> InferenceProviderMetadata {
        InferenceProviderMetadata::local(self.id())
    }

    async fn list_models(
        &self,
        ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>>;

    /// The name the model sees for the canonical tool `name` (for example
    /// `discovery.list`). Runtime text that names tools, such as tool
    /// guidance, uses this so it matches the advertised tool list. The
    /// default is the function-tool convention of OpenAI-compatible
    /// Responses and Chat Completions: characters outside `[A-Za-z0-9_-]`
    /// become `_`. Engines that name tools differently on the wire override it.
    fn tool_wire_name(&self, name: &str) -> String {
        crate::tool_schema::sanitize_tool_name(name)
    }

    /// Whether this engine puts the image a tool result carries under
    /// [`crate::transcript::VIEW_IMAGE_DISPLAY_KEY`] in front of `model`.
    ///
    /// This is separate from [`InferenceCapabilities::image_input`], which is
    /// about images the user attaches. An engine returns true only when its
    /// request mapping forwards tool-result images. Everywhere else the
    /// runtime sends the request without the image, appends a one-line notice
    /// to that tool result, hides screenshot-only tools and does not charge
    /// image tokens for it. The stored transcript is never changed, so
    /// switching to an engine that returns true shows it the same images.
    fn tool_result_image_input(&self, _model: &str) -> bool {
        false
    }

    /// Whether compaction must remain provider-owned, without local pruning or
    /// text-summary fallback. Native failures propagate to the caller.
    fn requires_native_compaction(&self) -> bool {
        false
    }

    /// Native, opaque provider compaction. Unsupported engines return None.
    /// The stream publishes a candidate boundary and one terminal completion.
    /// Hosts must stage candidates until successful terminal completion; failed
    /// attempts may report billable usage but must not replace replay history.
    async fn compact_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        _request: AgentInferenceRequest,
    ) -> anyhow::Result<Option<InferenceEventStream>> {
        Ok(None)
    }

    async fn stream_turn(
        &self,
        ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream>;
}
