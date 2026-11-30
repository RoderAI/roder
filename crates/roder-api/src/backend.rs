//! A complete agent runtime behind Roder's user interface.
//!
//! Backends own inference, tools, and conversation state. The UI only sends
//! user actions and renders normalized events. This is distinct from an
//! `InferenceEngine`, which participates in Roder's own tool loop.

use std::path::PathBuf;

use crate::inference::TokenUsage;
use crate::policy_mode::PolicyMode;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

mod automation;
mod queue;
mod session_entries;
mod terminal;
mod ui;
pub use automation::{BackendAutomation, BackendAutomationUpdate};
pub use queue::{
    BackendQueueCounts, BackendQueueMode, BackendQueueModes, BackendQueueModesUpdate,
    BackendQueueUpdate, BackendQueuedText,
};
pub use session_entries::{BackendSessionEntries, BackendSessionEntry, BackendSessionLabelUpdate};
pub use terminal::{
    BackendTerminalCommand, BackendTerminalCursor, BackendTerminalFrame, BackendTerminalInput,
};
pub use ui::{BackendUiAction, BackendUiLevel, BackendUiUpdate, BackendWidgetPlacement};

#[derive(Debug, Clone)]
pub struct BackendStart {
    pub cwd: PathBuf,
    pub model: Option<String>,
    pub resume_thread: Option<String>,
    pub policy_mode: PolicyMode,
}

/// A new session in the same workspace, optionally with the original prompt
/// at the branch point for the caller to put back in its composer.
pub struct BackendBranch {
    pub session: Box<dyn AgentBackendSession>,
    pub prompt: Option<String>,
    pub images: Vec<crate::transcript::InputImage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendBranchPoint {
    pub turn_id: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QueuedInputDisposition {
    Queued,
    Handled,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BackendEvent {
    TurnStarted {
        turn_id: String,
    },
    Text(String),
    Reasoning(String),
    QueuedInputDelivered(crate::transcript::UserMessage),
    ThreadNameChanged(Option<String>),
    Ui(BackendUiAction),
    QueueChanged(BackendQueueCounts),
    CompactionStarted,
    CompactionFinished(BackendCompaction),
    RetryScheduled {
        attempt: u32,
        max_attempts: u32,
        delay_ms: Option<u64>,
        details: crate::reliability::ReliabilityDetails,
    },
    Usage(TokenUsage),
    ProviderMetadata(serde_json::Value),
    ToolStarted {
        id: String,
        label: String,
        input: Option<serde_json::Value>,
    },
    ToolOutput {
        id: String,
        text: String,
    },
    ToolFinished {
        id: String,
        label: String,
        summary: String,
        is_error: bool,
    },
    FileChanged {
        path: String,
        change_type: String,
    },
    Approval {
        request_id: String,
        description: String,
    },
    Question {
        request_id: String,
        questions: Vec<BackendQuestion>,
    },
    QuestionExpired {
        request_id: String,
    },
    TurnFinished {
        turn_id: String,
        status: String,
    },
    Notice(String),
}

/// A context compaction performed by the backend, not by Roder's inference loop.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackendCompaction {
    pub compacted: bool,
    pub reason: Option<String>,
    pub estimated_tokens_before: u32,
    pub estimated_tokens_after: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackendCommand {
    pub name: String,
    pub description: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackendQuestion {
    pub id: String,
    pub text: String,
    pub options: Vec<String>,
    pub text_input: Option<BackendTextInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendTextInput {
    pub placeholder: String,
    pub prefill: String,
    pub multiline: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BackendThreadSnapshot {
    pub preview: String,
    pub name: Option<String>,
    pub parent_thread_id: Option<String>,
    pub reasoning: Option<String>,
    pub cwd: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub turns: Vec<BackendHistoryTurn>,
}

#[derive(Debug, Clone)]
pub struct BackendThreadSummary {
    pub id: String,
    pub model: String,
    pub snapshot: BackendThreadSnapshot,
}

/// Backend-owned session totals, distinct from usage on the current turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendSessionStats {
    pub user_messages: u64,
    pub assistant_messages: u64,
    pub tool_calls: u64,
    pub tool_results: u64,
    pub total_messages: u64,
    pub tokens: BackendSessionTokens,
    pub cost: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_usage: Option<BackendContextUsage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendSessionTokens {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendContextUsage {
    pub tokens: Option<u64>,
    pub context_window: u64,
    pub percent: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct BackendModel {
    pub provider: String,
    pub id: String,
    pub name: String,
    pub context_window: Option<u32>,
    pub is_default: bool,
    pub default_reasoning: String,
    pub reasoning_efforts: Vec<String>,
}

impl BackendModel {
    pub fn model_ref(&self, backend_id: &str) -> crate::model_ref::ModelRef {
        crate::model_ref::ModelRef {
            backend: crate::model_ref::normalize_backend_id(backend_id),
            provider: crate::catalog::normalize_provider_id(&self.provider),
            model_id: self.id.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackendHistoryTurn {
    pub id: String,
    pub status: String,
    pub started_at: Option<i64>,
    pub completed_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<TokenUsage>,
    pub items: Vec<BackendHistoryItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum BackendHistoryItem {
    User {
        id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<crate::transcript::InputImage>,
    },
    Agent {
        id: String,
        text: String,
    },
    Reasoning {
        id: String,
        text: String,
    },
    Compaction {
        id: String,
        summary: String,
    },
    Tool {
        id: String,
        name: String,
        input: Option<serde_json::Value>,
        output: Option<String>,
        status: String,
    },
    Other {
        id: String,
        payload: serde_json::Value,
    },
}

#[async_trait]
pub trait AgentBackend: Send + Sync {
    fn id(&self) -> &'static str;
    fn has_terminal(&self) -> bool {
        false
    }

    fn supports_thread_lifecycle(&self) -> bool {
        self.has_terminal()
    }

    /// Read saved history without launching an agent, when supported.
    async fn read_saved_thread(
        &self,
        _cwd: PathBuf,
        _id: &str,
    ) -> anyhow::Result<Option<BackendThreadSummary>> {
        Ok(None)
    }

    /// Copy the saved active branch or fork immediately before `from_turn_id`.
    /// The original session must remain usable under the same thread ID.
    async fn branch_thread(
        &self,
        _cwd: PathBuf,
        _thread_id: &str,
        _from_turn_id: Option<&str>,
        _policy_mode: PolicyMode,
    ) -> anyhow::Result<BackendBranch> {
        anyhow::bail!("conversation branching is not supported by this backend")
    }

    async fn connect(&self, start: BackendStart) -> anyhow::Result<Box<dyn AgentBackendSession>>;
    async fn connect_ephemeral(
        &self,
        _start: BackendStart,
    ) -> anyhow::Result<Box<dyn AgentBackendSession>> {
        anyhow::bail!("ephemeral sessions are not supported by this backend")
    }
    async fn list_threads(
        &self,
        cwd: PathBuf,
        limit: Option<usize>,
    ) -> anyhow::Result<Vec<BackendThreadSummary>>;
    async fn list_models(&self, cwd: PathBuf) -> anyhow::Result<Vec<BackendModel>>;
}

#[async_trait]
pub trait AgentBackendSession: Send {
    fn thread_id(&self) -> &str;
    fn model(&self) -> &str;
    fn reasoning(&self) -> &str;
    fn snapshot(&self) -> BackendThreadSnapshot;
    /// Refresh settings that the delegated runtime can change without a host request.
    async fn refresh_model_selection(&mut self) -> anyhow::Result<()> {
        Ok(())
    }
    /// Apply a selection to the running session without starting a turn.
    async fn select_model(
        &mut self,
        _model: Option<String>,
        _reasoning: Option<String>,
    ) -> anyhow::Result<()> {
        anyhow::bail!("live model selection is not supported by this backend")
    }
    /// Update the delegated runtime's context budget before its next turn.
    /// Backends without configurable GPT context budgets can ignore this hook.
    async fn set_context_budget(
        &mut self,
        _window: u32,
        _compaction_threshold: u32,
    ) -> anyhow::Result<()> {
        Ok(())
    }
    async fn send(
        &mut self,
        text: String,
        policy_mode: Option<PolicyMode>,
        model: Option<String>,
        reasoning: Option<String>,
    ) -> anyhow::Result<String>;
    async fn send_message(
        &mut self,
        message: crate::transcript::UserMessage,
        policy_mode: Option<PolicyMode>,
        model: Option<String>,
        reasoning: Option<String>,
    ) -> anyhow::Result<String> {
        anyhow::ensure!(
            message.images.is_empty(),
            "this backend does not support image input"
        );
        self.send(message.text, policy_mode, model, reasoning).await
    }
    async fn steer(&mut self, text: String) -> anyhow::Result<String> {
        self.send(text, None, None, None).await
    }
    async fn steer_message(
        &mut self,
        message: crate::transcript::UserMessage,
    ) -> anyhow::Result<String> {
        anyhow::ensure!(
            message.images.is_empty(),
            "this backend does not support image steering"
        );
        self.steer(message.text).await
    }
    /// Ask the delegated runtime to deliver input once it has finished its
    /// current work. Unlike starting a new turn, this keeps the active turn ID.
    async fn follow_up_message(
        &mut self,
        _message: crate::transcript::UserMessage,
    ) -> anyhow::Result<QueuedInputDisposition> {
        anyhow::bail!("native follow-ups are not supported by this backend")
    }
    async fn interrupt(&mut self) -> anyhow::Result<()>;
    async fn interrupt_with_queue(&mut self) -> anyhow::Result<BackendQueuedText> {
        self.interrupt().await?;
        Ok(BackendQueuedText::default())
    }
    async fn clear_queue(&mut self) -> anyhow::Result<BackendQueuedText> {
        anyhow::bail!("clearing native queues is not supported by this backend")
    }
    async fn abort_retry(&mut self) -> anyhow::Result<()> {
        anyhow::bail!("retry-only cancellation is not supported by this backend")
    }
    /// Commands supported by this running session in addition to Roder's own.
    async fn list_commands(&mut self) -> anyhow::Result<Vec<BackendCommand>> {
        Ok(Vec::new())
    }
    async fn branch_points(&mut self) -> anyhow::Result<Vec<BackendBranchPoint>> {
        anyhow::bail!("native branch points are not supported by this backend")
    }
    async fn session_entries(
        &mut self,
        _cursor: Option<&str>,
        _limit: usize,
    ) -> anyhow::Result<BackendSessionEntries> {
        anyhow::bail!("native session entries are not supported by this backend")
    }
    async fn rename(&mut self, _name: &str) -> anyhow::Result<String> {
        anyhow::bail!("renaming is not supported by this backend")
    }
    async fn session_stats(&mut self) -> anyhow::Result<BackendSessionStats> {
        anyhow::bail!("native session statistics are not supported by this backend")
    }
    /// Read native automation settings, optionally applying the given changes first.
    async fn automation(
        &mut self,
        _update: Option<BackendAutomationUpdate>,
    ) -> anyhow::Result<BackendAutomation> {
        anyhow::bail!("native automation settings are not supported by this backend")
    }
    async fn queue_modes(&mut self) -> anyhow::Result<BackendQueueModes> {
        anyhow::bail!("native queue modes are not supported by this backend")
    }
    async fn set_queue_modes(
        &mut self,
        _update: BackendQueueModesUpdate,
    ) -> anyhow::Result<BackendQueueModes> {
        anyhow::bail!("native queue modes are not supported by this backend")
    }
    /// Render an idle session as a bounded, self-contained HTML download.
    async fn export_html(&mut self) -> anyhow::Result<String> {
        anyhow::bail!("HTML export is not supported by this backend")
    }
    async fn compact(
        &mut self,
        _preserve_hint: Option<String>,
        _policy_mode: PolicyMode,
    ) -> anyhow::Result<BackendCompaction> {
        anyhow::bail!("context compaction is not supported by this backend")
    }
    async fn archive(&mut self) -> anyhow::Result<()>;
    async fn approve(&mut self, request_id: &str, approved: bool) -> anyhow::Result<()>;
    async fn answer(
        &mut self,
        request_id: &str,
        answers: Vec<(String, String)>,
    ) -> anyhow::Result<()>;
    async fn next_event(&mut self) -> anyhow::Result<BackendEvent>;

    async fn terminal_frame(&mut self) -> anyhow::Result<BackendTerminalFrame> {
        anyhow::bail!("this backend has no interactive terminal")
    }
    async fn terminal_input(&mut self, _input: BackendTerminalInput) -> anyhow::Result<()> {
        anyhow::bail!("this backend has no interactive terminal")
    }
    async fn terminal_resize(&mut self, _columns: u16, _rows: u16) -> anyhow::Result<()> {
        anyhow::bail!("this backend has no interactive terminal")
    }
    async fn shutdown(&mut self) -> anyhow::Result<()> {
        Ok(())
    }
}
