use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::events::{ThreadId, TurnId};
use crate::inference::TokenUsage;

pub type WorkflowRunId = String;
pub type WorkflowScriptId = String;
pub type WorkflowScriptHash = String;
pub type WorkflowPhaseId = String;
pub type WorkflowAgentRunId = String;
pub type WorkflowApprovalId = String;

/// The most agents one run may ever start.
pub const MAX_WORKFLOW_AGENTS: u32 = 1024;
const REPORT_PREVIEW_CHARS: usize = 512;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowScriptSourceKind {
    /// Written for this run and not saved.
    Generated,
    BuiltIn,
    User,
    Workspace,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowScriptSource {
    pub kind: WorkflowScriptSourceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowScriptPhase {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowScript {
    pub script_id: WorkflowScriptId,
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when_to_use: Option<String>,
    #[serde(default)]
    pub phases: Vec<WorkflowScriptPhase>,
    pub source: WorkflowScriptSource,
    pub hash: WorkflowScriptHash,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowRunStatus {
    AwaitingApproval,
    Running,
    /// Starts no new agents until it is resumed. See `pause_reason`.
    Paused,
    /// Roder exited while it ran. Resuming replays the saved answers.
    Interrupted,
    Completed,
    Failed,
    Stopped,
}

impl WorkflowRunStatus {
    /// Whether the run has ended for good.
    pub fn is_final(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Stopped)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowPhaseStatus {
    #[default]
    Queued,
    Running,
    Completed,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowAgentStatus {
    #[default]
    Queued,
    Running,
    Completed,
    Failed,
    Timeout,
    Cancelled,
}

impl WorkflowAgentStatus {
    pub fn is_final(self) -> bool {
        !matches!(self, Self::Queued | Self::Running)
    }

    pub fn is_failure(self) -> bool {
        matches!(self, Self::Failed | Self::Timeout | Self::Cancelled)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunLimits {
    pub max_concurrent_agents: u32,
    /// The agent budget. A run that needs more pauses until it is raised.
    pub max_agents_per_run: u32,
    pub default_agent_timeout_seconds: u64,
    pub default_run_timeout_seconds: u64,
    pub max_report_bytes: u64,
}

impl Default for WorkflowRunLimits {
    fn default() -> Self {
        Self {
            max_concurrent_agents: 16,
            max_agents_per_run: 128,
            default_agent_timeout_seconds: 1_800,
            default_run_timeout_seconds: 14_400,
            max_report_bytes: 65_536,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowApprovalDecision {
    RunOnce,
    AlwaysForScriptAndWorkspace,
    Deny,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowApproval {
    pub approval_id: WorkflowApprovalId,
    pub decision: WorkflowApprovalDecision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub decided_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowPhase {
    pub phase_id: WorkflowPhaseId,
    pub name: String,
    pub status: WorkflowPhaseStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Agents in this phase that have not finished.
    #[serde(default)]
    pub queued_agents: u32,
    #[serde(default)]
    pub completed_agents: u32,
    #[serde(default)]
    pub failed_agents: u32,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub started_at: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub completed_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowAgentRun {
    pub agent_id: WorkflowAgentRunId,
    pub phase_id: WorkflowPhaseId,
    pub description: String,
    pub status: WorkflowAgentStatus,
    #[serde(default)]
    pub readonly: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The agent's own conversation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<TokenUsage>,
    /// The start of the agent's answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub started_at: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub completed_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunSummary {
    pub run_id: WorkflowRunId,
    pub status: WorkflowRunStatus,
    pub title: String,
    #[serde(default)]
    pub phase_count: u32,
    #[serde(default)]
    pub completed_phase_count: u32,
    #[serde(default)]
    pub agent_count: u32,
    #[serde(default)]
    pub completed_agent_count: u32,
    #[serde(default)]
    pub failed_agent_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<TokenUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_preview: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRun {
    pub run_id: WorkflowRunId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    pub workspace: String,
    pub script: WorkflowScript,
    /// What the script receives: `null`, a JSON value, or `{query, objective}`.
    #[serde(default)]
    pub arguments: serde_json::Value,
    pub status: WorkflowRunStatus,
    pub limits: WorkflowRunLimits,
    #[serde(default)]
    pub phases: Vec<WorkflowPhase>,
    #[serde(default)]
    pub agents: Vec<WorkflowAgentRun>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<WorkflowApproval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pause_reason: Option<String>,
    /// What the script returned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub started_at: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub completed_at: Option<OffsetDateTime>,
}

impl WorkflowRun {
    pub fn summary(&self) -> WorkflowRunSummary {
        let mut usage = TokenUsage::default();
        for agent in &self.agents {
            if let Some(agent_usage) = &agent.usage {
                usage.add_assign(agent_usage);
            }
        }
        let agents = |matches: fn(WorkflowAgentStatus) -> bool| {
            self.agents
                .iter()
                .filter(|agent| matches(agent.status))
                .count() as u32
        };
        WorkflowRunSummary {
            run_id: self.run_id.clone(),
            status: self.status,
            title: self.script.name.clone(),
            phase_count: self.phases.len() as u32,
            completed_phase_count: self
                .phases
                .iter()
                .filter(|phase| phase.status == WorkflowPhaseStatus::Completed)
                .count() as u32,
            agent_count: self.agents.len() as u32,
            completed_agent_count: agents(|status| status == WorkflowAgentStatus::Completed),
            failed_agent_count: agents(WorkflowAgentStatus::is_failure),
            usage: (!usage.is_empty()).then_some(usage),
            elapsed_ms: self.started_at.map(|started| {
                let ended = self.completed_at.unwrap_or_else(OffsetDateTime::now_utc);
                (ended - started).whole_milliseconds().max(0) as u64
            }),
            report_preview: self
                .report
                .as_ref()
                .map(|report| report.chars().take(REPORT_PREVIEW_CHARS).collect()),
        }
    }
}

macro_rules! workflow_event {
    ($name:ident { $($field:ident : $ty:ty),* $(,)? }) => {
        #[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
        #[serde(rename_all = "camelCase")]
        pub struct $name {
            pub run_id: WorkflowRunId,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub thread_id: Option<ThreadId>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub turn_id: Option<TurnId>,
            $(pub $field: $ty,)*
            #[serde(with = "time::serde::rfc3339")]
            pub timestamp: OffsetDateTime,
        }
    };
}

workflow_event!(WorkflowApprovalRequested {
    approval_id: WorkflowApprovalId,
    run: WorkflowRun
});
workflow_event!(WorkflowRunApproved {
    approval: WorkflowApproval
});
workflow_event!(WorkflowRunDenied {
    approval: WorkflowApproval
});
workflow_event!(WorkflowRunStarted { run: WorkflowRun });
workflow_event!(WorkflowPhaseStarted {
    phase: WorkflowPhase
});
workflow_event!(WorkflowPhaseCompleted {
    phase: WorkflowPhase
});
workflow_event!(WorkflowAgentQueued {
    agent: WorkflowAgentRun
});
workflow_event!(WorkflowAgentStarted {
    agent: WorkflowAgentRun
});
workflow_event!(WorkflowAgentCompleted {
    agent: WorkflowAgentRun
});
workflow_event!(WorkflowAgentFailed {
    agent: WorkflowAgentRun,
    error: String
});
workflow_event!(WorkflowRunPaused { reason: String });
workflow_event!(WorkflowRunResumed {
    status: WorkflowRunStatus
});
workflow_event!(WorkflowRunStopped {
    reason: Option<String>,
    summary: WorkflowRunSummary
});
workflow_event!(WorkflowRunCompleted {
    summary: WorkflowRunSummary,
    report: String
});
workflow_event!(WorkflowRunFailed {
    error: String,
    summary: WorkflowRunSummary
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workflow_run_uses_camel_case_wire_shape() {
        let run = WorkflowRun {
            run_id: "run-1".into(),
            thread_id: Some("thread-1".into()),
            turn_id: None,
            workspace: "/repo".into(),
            script: WorkflowScript {
                script_id: "script-1".into(),
                name: "audit".into(),
                description: "Audit the repo".into(),
                when_to_use: None,
                phases: vec![WorkflowScriptPhase {
                    title: "Scout".into(),
                    detail: None,
                }],
                source: WorkflowScriptSource {
                    kind: WorkflowScriptSourceKind::BuiltIn,
                    path: None,
                },
                hash: "abc".into(),
                body: None,
            },
            arguments: serde_json::Value::Null,
            status: WorkflowRunStatus::AwaitingApproval,
            limits: WorkflowRunLimits::default(),
            phases: vec![WorkflowPhase {
                phase_id: "Scout".into(),
                name: "Scout".into(),
                status: WorkflowPhaseStatus::Queued,
                description: None,
                queued_agents: 2,
                completed_agents: 0,
                failed_agents: 0,
                started_at: None,
                completed_at: None,
            }],
            agents: Vec::new(),
            approval: None,
            pause_reason: None,
            report: None,
            error: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
            started_at: None,
            completed_at: None,
        };

        let value = serde_json::to_value(&run).unwrap();

        assert_eq!(value["runId"], "run-1");
        assert_eq!(value["status"], "awaitingApproval");
        assert_eq!(value["script"]["source"]["kind"], "builtIn");
        assert_eq!(value["phases"][0]["queuedAgents"], 2);
        let decoded: WorkflowRun = serde_json::from_value(value).unwrap();
        assert_eq!(decoded, run);
    }
}
