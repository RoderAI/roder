use std::fmt::Write as _;
use std::sync::Arc;

use roder_api::tools::{ToolExecutionContext, ToolExecutor, ToolRegistry, ToolResult, ToolSpec};
use serde::Deserialize;
use serde_json::json;
use unicode_normalization::UnicodeNormalization as _;

use super::message_board::{self, AGENT_MESSAGE_BOARD};

pub(super) const SPAWN_AGENT: &str = "spawn_agent";
pub(super) const SEND_MESSAGE: &str = "send_message";
pub(super) const FOLLOWUP_TASK: &str = "followup_task";
pub(super) const WAIT_AGENT: &str = "wait_agent";
pub(super) const LIST_AGENTS: &str = "list_agents";
pub(super) const INTERRUPT_AGENT: &str = "interrupt_agent";
pub(super) const MIN_WAIT_TIMEOUT_MS: u64 = 10_000;
pub(super) const DEFAULT_WAIT_TIMEOUT_MS: u64 = 30_000;
pub(super) const MAX_WAIT_TIMEOUT_MS: u64 = 3_600_000;
/// Shared by every tool that addresses an existing agent.
pub(super) const AGENT_TARGET: &str = "Task name, path, member id or thread id.";

pub(crate) fn contribute_agent_control_tools(registry: &mut ToolRegistry) -> anyhow::Result<()> {
    for kind in AgentControlToolKind::all() {
        registry.register(Arc::new(AgentControlTool { kind }))?;
    }
    Ok(())
}

pub(crate) fn is_agent_control_tool(name: &str) -> bool {
    matches!(
        name,
        SPAWN_AGENT
            | SEND_MESSAGE
            | FOLLOWUP_TASK
            | WAIT_AGENT
            | LIST_AGENTS
            | INTERRUPT_AGENT
            | AGENT_MESSAGE_BOARD
    )
}

#[derive(Debug, Clone, Copy)]
enum AgentControlToolKind {
    SpawnAgent,
    SendMessage,
    MessageBoard,
    FollowupTask,
    WaitAgent,
    ListAgents,
    InterruptAgent,
}

impl AgentControlToolKind {
    fn all() -> [Self; 7] {
        [
            Self::SpawnAgent,
            Self::SendMessage,
            Self::MessageBoard,
            Self::FollowupTask,
            Self::WaitAgent,
            Self::ListAgents,
            Self::InterruptAgent,
        ]
    }

    fn name(self) -> &'static str {
        match self {
            Self::SpawnAgent => SPAWN_AGENT,
            Self::SendMessage => SEND_MESSAGE,
            Self::MessageBoard => AGENT_MESSAGE_BOARD,
            Self::FollowupTask => FOLLOWUP_TASK,
            Self::WaitAgent => WAIT_AGENT,
            Self::ListAgents => LIST_AGENTS,
            Self::InterruptAgent => INTERRUPT_AGENT,
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::SpawnAgent => {
                "Spawn a subagent with a canonical task path. It inherits the live model and reasoning unless overridden and can spawn its own agents up to five levels below /root."
            }
            Self::MessageBoard => {
                "Durable message board shared by this agent team: channels, posts, notices, and claimable work items."
            }
            Self::SendMessage => {
                "Queue a message for an agent without starting a turn. A running agent receives it at its next inference boundary."
            }
            Self::FollowupTask => "Send work to a non-root agent, starting a turn if it is idle.",
            Self::WaitAgent => "Wait for one or more agents to report a terminal result.",
            Self::ListAgents => "List live agents in the caller's canonical task tree.",
            Self::InterruptAgent => {
                "Interrupt a non-root agent's current turn; the agent stays reusable."
            }
        }
    }

    fn parameters(self) -> serde_json::Value {
        match self {
            Self::SpawnAgent => json!({
                "type": "object",
                "properties": {
                    "task_name": {
                        "type": "string",
                        "description": "Normalized into one path segment; address the agent by the returned canonical task_name."
                    },
                    "message": { "type": "string", "description": "Initial prompt." },
                    "agent_type": {
                        "type": "string",
                        "description": "Label only (e.g. release-audit); selects no model, provider or tools. Allowed with a full-history fork."
                    },
                    "model": { "type": "string" },
                    "model_provider": { "type": "string" },
                    "reasoning_effort": { "type": "string" },
                    "fork_turns": {
                        "type": "string",
                        "description": "History to fork: `all` (default), `none`, or a positive integer string N for the latest N turns. With `all`, model, model_provider and reasoning_effort overrides are rejected."
                    },
                    "workspace_isolation": {
                        "type": "string",
                        "enum": ["shared", "worktree"],
                        "description": "shared (default): the caller's workspace. worktree: a new local Git checkout of committed HEAD without uncommitted changes, rejected for dirty sources and remote runners, kept after completion until explicitly cleaned up."
                    }
                },
                "required": ["task_name", "message"],
                "additionalProperties": false
            }),
            Self::MessageBoard => message_board::parameters(),
            Self::SendMessage | Self::FollowupTask => json!({
                "type": "object",
                "properties": {
                    "target": { "type": "string", "description": AGENT_TARGET },
                    "message": { "type": "string" }
                },
                "required": ["target", "message"],
                "additionalProperties": false
            }),
            Self::WaitAgent => json!({
                "type": "object",
                "properties": {
                    "target": {
                        "type": "string",
                        "description": "Omit to wait for any agent this thread owns."
                    },
                    "timeout_ms": {
                        "type": "integer",
                        "minimum": MIN_WAIT_TIMEOUT_MS,
                        "maximum": MAX_WAIT_TIMEOUT_MS,
                        "default": DEFAULT_WAIT_TIMEOUT_MS
                    }
                },
                "additionalProperties": false
            }),
            Self::ListAgents => json!({
                "type": "object",
                "properties": {
                    "path_prefix": { "type": "string" }
                },
                "additionalProperties": false
            }),
            Self::InterruptAgent => json!({
                "type": "object",
                "properties": {
                    "target": { "type": "string", "description": AGENT_TARGET }
                },
                "required": ["target"],
                "additionalProperties": false
            }),
        }
    }
}

struct AgentControlTool {
    kind: AgentControlToolKind,
}

#[async_trait::async_trait]
impl ToolExecutor for AgentControlTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.kind.name().to_string(),
            description: self.kind.description().to_string(),
            parameters: self.kind.parameters(),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: roder_api::tools::ToolCall,
    ) -> anyhow::Result<ToolResult> {
        Ok(ToolResult {
            id: call.id,
            name: call.name,
            text: "agent control tools are executed by the runtime control plane".to_string(),
            data: json!({
                "error": {
                    "kind": "runtime_control_required",
                    "message": "agent control tools must run through Runtime::route_tool_call"
                }
            }),
            is_error: true,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SpawnAgentArgs {
    pub(super) task_name: String,
    pub(super) message: String,
    #[serde(default)]
    pub(super) agent_type: Option<String>,
    #[serde(default)]
    pub(super) model: Option<String>,
    #[serde(default)]
    pub(super) model_provider: Option<String>,
    #[serde(default)]
    pub(super) reasoning_effort: Option<String>,
    #[serde(default)]
    pub(super) fork_turns: Option<String>,
    #[serde(default)]
    pub(super) workspace_isolation: Option<roder_api::forks::AgentWorkspaceIsolation>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MessageAgentArgs {
    pub(super) target: String,
    pub(super) message: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WaitAgentArgs {
    #[serde(default)]
    pub(super) target: Option<String>,
    #[serde(default)]
    pub(super) timeout_ms: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ListAgentsArgs {
    #[serde(default)]
    pub(super) path_prefix: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct InterruptAgentArgs {
    pub(super) target: String,
}

pub(super) fn normalized_optional(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub(super) fn normalize_fork_turns(value: Option<&str>) -> Result<String, &'static str> {
    let value = value.map(str::trim).filter(|value| !value.is_empty());
    match value {
        None => Ok("all".to_string()),
        Some(value) if value.eq_ignore_ascii_case("all") => Ok("all".to_string()),
        Some(value) if value.eq_ignore_ascii_case("none") => Ok("none".to_string()),
        Some(value) => value
            .parse::<usize>()
            .ok()
            .filter(|turns| *turns > 0)
            .map(|turns| turns.to_string())
            .ok_or("fork_turns must be `none`, `all`, or a positive integer string"),
    }
}

pub(super) fn normalize_task_name(task_name: &str) -> Option<String> {
    let name = task_name.trim().nfc().collect::<String>().to_lowercase();
    let name = name.nfc().collect::<String>();
    if name.is_empty() {
        return None;
    }
    let segment = name
        .split(|ch: char| ch != '_' && !ch.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("_");
    if !segment.is_empty() {
        return Some(segment);
    }
    // Give punctuation- and emoji-only names a stable path segment as well.
    let mut segment = String::from("task");
    for ch in name.chars() {
        write!(segment, "_{:x}", u32::from(ch)).expect("writing to a String cannot fail");
    }
    Some(segment)
}

pub(super) fn full_history_selection_overrides_present(
    fork_turns: &str,
    model: Option<&str>,
    model_provider: Option<&str>,
    reasoning_effort: Option<&str>,
) -> bool {
    fork_turns == "all"
        && (model.is_some() || model_provider.is_some() || reasoning_effort.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_v2_tool_surface_uses_interrupt_without_close_alias() {
        let names = AgentControlToolKind::all()
            .into_iter()
            .map(AgentControlToolKind::name)
            .collect::<Vec<_>>();
        assert!(names.contains(&INTERRUPT_AGENT));
        assert!(!names.contains(&"close_agent"));
        assert!(!is_agent_control_tool("close_agent"));
    }

    #[test]
    fn fork_turns_defaults_to_all_and_normalizes_supported_values() {
        assert_eq!(normalize_fork_turns(None), Ok("all".to_string()));
        assert_eq!(normalize_fork_turns(Some(" ALL ")), Ok("all".to_string()));
        assert_eq!(normalize_fork_turns(Some("none")), Ok("none".to_string()));
        assert_eq!(normalize_fork_turns(Some("003")), Ok("3".to_string()));
        assert!(normalize_fork_turns(Some("0")).is_err());
        assert!(normalize_fork_turns(Some("banana")).is_err());
    }

    #[test]
    fn task_names_normalize_to_stable_path_segments() {
        for (name, expected) in [
            ("worker", "worker"),
            ("__task__3_", "__task__3_"),
            ("  Review-Code / Phase 2  ", "review_code_phase_2"),
            ("../../Deploy", "deploy"),
            ("RÉSUMÉ 审核", "résumé_审核"),
            ("RE\u{301}SUME\u{301} 审核", "résumé_审核"),
            ("🧪", "task_1f9ea"),
            ("..", "task_2e_2e"),
        ] {
            assert_eq!(normalize_task_name(name).as_deref(), Some(expected));
            assert_eq!(normalize_task_name(expected).as_deref(), Some(expected));
        }
        assert_eq!(normalize_task_name(" \t\n"), None);
    }

    #[test]
    fn full_history_forks_reject_selection_overrides_but_allow_labels() {
        assert!(full_history_selection_overrides_present(
            "all",
            Some("gpt-5.6-terra"),
            None,
            None
        ));
        assert!(full_history_selection_overrides_present(
            "all",
            None,
            Some("codex"),
            None
        ));
        assert!(full_history_selection_overrides_present(
            "all",
            None,
            None,
            Some("high")
        ));
        assert!(!full_history_selection_overrides_present(
            "3",
            Some("gpt-5.6-terra"),
            Some("codex"),
            Some("high")
        ));
        assert!(!full_history_selection_overrides_present(
            "all", None, None, None
        ));
    }

    #[test]
    fn spawn_schema_allows_a_label_with_full_history() {
        let schema = AgentControlToolKind::SpawnAgent.parameters();
        let agent_type = schema
            .pointer("/properties/agent_type/description")
            .and_then(serde_json::Value::as_str)
            .expect("agent_type description");
        let fork_turns = schema
            .pointer("/properties/fork_turns/description")
            .and_then(serde_json::Value::as_str)
            .expect("fork_turns description");

        assert!(agent_type.contains("Allowed with a full-history fork"));
        assert!(fork_turns.contains("overrides are rejected"));
        assert!(!fork_turns.contains("agent_type"));
    }

    #[test]
    fn workspace_isolation_is_opt_in_and_independent_of_history() {
        use roder_api::forks::AgentWorkspaceIsolation;
        for value in [
            json!({"task_name": "child", "message": "work"}),
            json!({"task_name": "child", "message": "work", "workspace_isolation": null}),
        ] {
            let args: SpawnAgentArgs = serde_json::from_value(value).unwrap();
            assert_eq!(
                args.workspace_isolation.unwrap_or_default(),
                AgentWorkspaceIsolation::Shared
            );
        }
        let args: SpawnAgentArgs = serde_json::from_value(json!({
            "task_name": "child", "message": "work",
            "fork_turns": "all", "workspace_isolation": "worktree",
        }))
        .unwrap();
        assert_eq!(
            args.workspace_isolation,
            Some(AgentWorkspaceIsolation::Worktree)
        );
        assert!(
            serde_json::from_value::<SpawnAgentArgs>(json!({
                "task_name": "child", "message": "work", "workspace_isolation": "unknown",
            }))
            .is_err()
        );
        assert_eq!(
            AgentControlToolKind::SpawnAgent
                .parameters()
                .pointer("/properties/workspace_isolation/enum"),
            Some(&json!(["shared", "worktree"]))
        );
    }

    #[test]
    fn wait_schema_advertises_codex_v2_timeout_bounds() {
        let schema = AgentControlToolKind::WaitAgent.parameters();
        assert_eq!(
            schema.pointer("/properties/timeout_ms/minimum"),
            Some(&json!(MIN_WAIT_TIMEOUT_MS))
        );
        assert_eq!(
            schema.pointer("/properties/timeout_ms/maximum"),
            Some(&json!(MAX_WAIT_TIMEOUT_MS))
        );
    }
}
