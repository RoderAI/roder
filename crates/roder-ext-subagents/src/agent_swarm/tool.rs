use std::sync::Arc;

use roder_api::events::{ThreadId, TurnId};
use roder_api::subagents::{
    AgentSwarmChildKind, AgentSwarmChildOutcome, AgentSwarmChildSpec, AgentSwarmConfig,
    AgentSwarmProgressSink, AgentSwarmProgressSnapshot, AgentSwarmRequest, AgentSwarmResult,
    SubagentDispatcher, SubagentExitReason, SubagentRequest, build_agent_swarm_specs,
};
use roder_api::tools::{
    ToolCall, ToolExecutionContext, ToolExecutionHandles, ToolExecutor, ToolResult, ToolSpec,
};
use roder_api::trace::SubagentTraceSink;
use serde_json::{Value, json};

use super::{
    AGENT_SWARM_TOOL, AgentSwarmCancel, AgentSwarmChildLauncher, AgentSwarmChildRun,
    AgentSwarmProgressObserver, run_agent_swarm_with_observer,
};
use crate::role_selection::{configured_role_catalog, validate_configured_subagent_type};

const AGENT_SWARM_DESCRIPTION: &str = "Launch many subagents from one prompt template, resume \
existing subagents, or both. Provide a `prompt_template` containing the exact placeholder \
`{{item}}` and an `items` array (at least two) whose values fill the placeholder, or pass \
`resume_agent_ids` mapping existing agent ids to continuation prompts. This tool must be the \
only tool call in the response; issue multiple swarms sequentially.";

/// Maps a child swarm spec onto a canonical [`SubagentRequest`] and dispatches
/// it through a [`SubagentDispatcher`].
///
/// Note: the in-process dispatcher has no true "resume an existing agent id"
/// path yet, so resumed children are dispatched as fresh runs with the resume
/// prompt; the returned child thread id is surfaced as the `agent_id` so the
/// lead model can keep iterating.
pub struct DispatcherChildLauncher {
    dispatcher: Arc<dyn SubagentDispatcher>,
    parent_thread_id: ThreadId,
    parent_turn_id: TurnId,
    trace_sink: Option<Arc<dyn SubagentTraceSink>>,
    /// Parent turn handles (workspace, process runner, ...) so each child can
    /// operate on the same repository instead of failing with
    /// "workspace handle is not available".
    handles: ToolExecutionHandles,
    description: String,
    subagent_type: Option<String>,
    timeout_seconds: Option<u64>,
    /// Live parent provider/model inherited when children omit overrides.
    parent_model: Option<String>,
    parent_provider: Option<String>,
}

impl DispatcherChildLauncher {
    fn child_description(&self, spec: &AgentSwarmChildSpec) -> String {
        let label = match spec.kind {
            AgentSwarmChildKind::Resume => "resume".to_string(),
            AgentSwarmChildKind::Spawn => self
                .subagent_type
                .clone()
                .unwrap_or_else(|| "swarm".to_string()),
        };
        format!("{} #{} ({label})", self.description, spec.index)
    }
}

#[async_trait::async_trait]
impl AgentSwarmChildLauncher for DispatcherChildLauncher {
    async fn launch(&self, spec: AgentSwarmChildSpec) -> AgentSwarmChildRun {
        let request = SubagentRequest {
            description: self.child_description(&spec),
            prompt: spec.prompt.clone(),
            subagent_type: self.subagent_type.clone(),
            model: self.parent_model.clone(),
            provider: self.parent_provider.clone(),
            tools: None,
            lane: None,
            max_concurrent: None,
            allowed_tools: None,
            parent_deadline_seconds: None,
            inputs: None,
            timeout_seconds: self.timeout_seconds,
        };

        match self
            .dispatcher
            .dispatch_with_context(
                self.parent_thread_id.clone(),
                self.parent_turn_id.clone(),
                request,
                self.trace_sink.clone(),
                self.handles.clone(),
            )
            .await
        {
            Ok(result) => AgentSwarmChildRun {
                agent_id: Some(result.thread_id),
                outcome: outcome_for_exit(&result.exit_reason),
                body: result.final_message,
                usage: result.usage,
                rate_limited: false,
            },
            Err(err) => {
                let message = err.to_string();
                let rate_limited = is_rate_limit_error(&message);
                AgentSwarmChildRun {
                    agent_id: None,
                    outcome: AgentSwarmChildOutcome::Failed,
                    body: message,
                    usage: None,
                    rate_limited,
                }
            }
        }
    }
}

/// Heuristic classifier for provider rate-limit failures, so the swarm
/// scheduler can requeue the child with backoff rather than failing it.
fn is_rate_limit_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("rate limit")
        || lower.contains("rate_limit")
        || lower.contains("ratelimit")
        || lower.contains("too many requests")
        || lower.contains("429")
}

fn outcome_for_exit(exit: &SubagentExitReason) -> AgentSwarmChildOutcome {
    match exit {
        SubagentExitReason::Completed => AgentSwarmChildOutcome::Completed,
        SubagentExitReason::Cancelled => AgentSwarmChildOutcome::Aborted,
        SubagentExitReason::MaxTurns | SubagentExitReason::Timeout | SubagentExitReason::Failed => {
            AgentSwarmChildOutcome::Failed
        }
    }
}

/// The model-facing `agent_swarm` tool.
pub struct AgentSwarmTool {
    dispatcher: Arc<dyn SubagentDispatcher>,
    config: AgentSwarmConfig,
}

impl AgentSwarmTool {
    pub fn new(dispatcher: Arc<dyn SubagentDispatcher>, config: AgentSwarmConfig) -> Self {
        Self {
            dispatcher,
            config: config.clamped(),
        }
    }
}

#[async_trait::async_trait]
impl ToolExecutor for AgentSwarmTool {
    fn execution_mode(&self) -> roder_api::tools::ToolExecutionMode {
        roder_api::tools::ToolExecutionMode::Coordinator
    }

    fn spec(&self) -> ToolSpec {
        let roles = configured_role_catalog(&self.dispatcher.definitions());
        ToolSpec {
            name: AGENT_SWARM_TOOL.to_string(),
            description: format!(
                "{AGENT_SWARM_DESCRIPTION} This tool dispatches configured roles only. Available exact role IDs and declared tools: {roles}. Lane names are not role IDs; use spawn_agent for generic repository work when available."
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "description": {
                        "type": "string",
                        "description": "Short description for the whole swarm."
                    },
                    "subagent_type": {
                        "type": "string",
                        "description": format!("Optional exact configured role ID used for every spawned child. Available roles: {roles}. Lane names such as scout are not role IDs.")
                    },
                    "prompt_template": {
                        "type": "string",
                        "description": "Prompt for each spawned child. The literal {{item}} placeholder is replaced with each item value."
                    },
                    "items": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Values that fill {{item}}; each launches one new child (at least two unless resume_agent_ids is provided)."
                    },
                    "resume_agent_ids": {
                        "type": "object",
                        "additionalProperties": { "type": "string" },
                        "description": "Map of existing subagent agent_id to the prompt used to resume it. Resumed children are launched before new ones."
                    }
                },
                "required": ["description"],
                "additionalProperties": false
            }),
        }
    }

    async fn execute(
        &self,
        ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        let request: AgentSwarmRequest = match serde_json::from_value(call.arguments) {
            Ok(request) => request,
            Err(err) => {
                return Ok(error_result(
                    call.id,
                    call.name,
                    "invalid_arguments",
                    err.to_string(),
                ));
            }
        };
        let definitions = self.dispatcher.definitions();
        if let Err(err) =
            validate_configured_subagent_type(&definitions, request.subagent_type.as_deref())
        {
            return Ok(error_result(
                call.id,
                call.name,
                "unknown_subagent_type",
                err.to_string(),
            ));
        }

        let specs = match build_agent_swarm_specs(&request, &self.config) {
            Ok(specs) => specs,
            Err(err) => {
                return Ok(error_result(
                    call.id,
                    call.name,
                    "invalid_arguments",
                    err.to_string(),
                ));
            }
        };
        let parent_selection = ctx.handles.parent_model_selection.clone();
        let launcher: Arc<dyn AgentSwarmChildLauncher> = Arc::new(DispatcherChildLauncher {
            dispatcher: self.dispatcher.clone(),
            parent_thread_id: ctx.thread_id.clone(),
            parent_turn_id: ctx.turn_id.clone(),
            trace_sink: ctx.handles.subagent_trace_sink.clone(),
            handles: ctx.handles.clone(),
            description: request.description.clone(),
            subagent_type: request.subagent_type.clone(),
            timeout_seconds: self.config.child_timeout_seconds,
            parent_model: parent_selection.as_ref().map(|s| s.model.clone()),
            parent_provider: parent_selection.as_ref().map(|s| s.provider.clone()),
        });

        // When the runtime supplied a progress sink, publish a live tick as each
        // child resolves so clients can render "N/total done" mid-swarm.
        let observer: Option<Arc<dyn AgentSwarmProgressObserver>> =
            ctx.handles.swarm_progress_sink.clone().map(|sink| {
                Arc::new(SwarmProgressEmitter {
                    sink,
                    thread_id: ctx.thread_id.clone(),
                    turn_id: ctx.turn_id.clone(),
                    tool_id: call.id.clone(),
                }) as Arc<dyn AgentSwarmProgressObserver>
            });

        let result = run_agent_swarm_with_observer(
            launcher,
            specs,
            &self.config,
            AgentSwarmCancel::new(),
            observer,
        )
        .await;

        Ok(swarm_tool_result(call.id, call.name, result))
    }
}

/// Bridges the scheduler's [`AgentSwarmProgressObserver`] onto the runtime's
/// [`AgentSwarmProgressSink`], stamping each snapshot with the thread/turn/tool
/// ids so the runtime can emit a bus event without the scheduler knowing them.
struct SwarmProgressEmitter {
    sink: Arc<dyn AgentSwarmProgressSink>,
    thread_id: ThreadId,
    turn_id: TurnId,
    tool_id: String,
}

#[async_trait::async_trait]
impl AgentSwarmProgressObserver for SwarmProgressEmitter {
    async fn on_progress(&self, snapshot: AgentSwarmProgressSnapshot) {
        self.sink
            .emit_progress(&self.thread_id, &self.turn_id, &self.tool_id, snapshot)
            .await;
    }
}

fn swarm_tool_result(id: String, name: String, result: AgentSwarmResult) -> ToolResult {
    let summary = result.summary_line();
    let text = result.render_text();
    let data = json!({
        "summary": summary,
        "agent_swarm": serde_json::to_value(&result).unwrap_or(Value::Null),
    });
    ToolResult {
        id,
        name,
        text,
        data,
        is_error: false,
    }
}

fn error_result(id: String, name: String, kind: &'static str, message: String) -> ToolResult {
    ToolResult {
        id,
        name,
        text: message.clone(),
        data: json!({ "error": { "kind": kind, "message": message } }),
        is_error: true,
    }
}
