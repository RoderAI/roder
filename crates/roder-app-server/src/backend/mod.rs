//! Maps Roder's app-server methods and events to a complete agent backend.
//! Clients keep using the Roder protocol regardless of who runs the agent.

use std::collections::HashMap;
use std::sync::Arc;

use roder_api::backend::{
    AgentBackend, AgentBackendSession, BackendAutomation, BackendAutomationUpdate,
    BackendBranchPoint, BackendCommand, BackendQueueModes, BackendQueueModesUpdate,
    BackendQueuedText, BackendSessionEntries, BackendSessionStats, BackendTerminalFrame,
    BackendTerminalInput, QueuedInputDisposition,
};
use roder_api::events::{ApprovalResolved, RoderEvent, UserInputResolved};
use roder_api::inference_routing::ModelSelectionMode;
use roder_api::policy_mode::PolicyMode;
use roder_api::transcript::UserMessage;
use roder_core::Runtime;
use roder_protocol::{
    Item, JsonRpcError, JsonRpcRequest, Thread, ThreadReadResult, ThreadStartParams, Turn,
    TurnInputItem,
};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio::sync::{Mutex, RwLock, mpsc, oneshot};

#[derive(Clone)]
pub(super) struct ThreadHandle {
    thread: Arc<RwLock<Thread>>,
    commands: mpsc::Sender<Command>,
    ephemeral: bool,
    policy_mode: Option<PolicyMode>,
}

pub(super) enum Command {
    Send(
        UserMessage,
        Option<PolicyMode>,
        Option<String>,
        Option<String>,
        oneshot::Sender<anyhow::Result<String>>,
    ),
    Steer(String, UserMessage, oneshot::Sender<anyhow::Result<String>>),
    FollowUp(
        String,
        UserMessage,
        oneshot::Sender<anyhow::Result<QueuedInputDisposition>>,
    ),
    Interrupt(
        Option<String>,
        oneshot::Sender<anyhow::Result<BackendQueuedText>>,
    ),
    ClearQueue(String, oneshot::Sender<anyhow::Result<BackendQueuedText>>),
    AbortRetry(String, oneshot::Sender<anyhow::Result<()>>),
    SelectModel(String, String, String, ModelSelectionReply),
    ListCommands(oneshot::Sender<anyhow::Result<Vec<BackendCommand>>>),
    BranchPoints(oneshot::Sender<anyhow::Result<Vec<BackendBranchPoint>>>),
    SessionEntries(
        Option<String>,
        usize,
        oneshot::Sender<anyhow::Result<BackendSessionEntries>>,
    ),
    Rename(String, oneshot::Sender<anyhow::Result<String>>),
    Stats(oneshot::Sender<anyhow::Result<BackendSessionStats>>),
    Automation(
        Option<BackendAutomationUpdate>,
        oneshot::Sender<anyhow::Result<BackendAutomation>>,
    ),
    QueueModes(oneshot::Sender<anyhow::Result<BackendQueueModes>>),
    SetQueueModes(
        BackendQueueModesUpdate,
        oneshot::Sender<anyhow::Result<BackendQueueModes>>,
    ),
    ExportHtml(oneshot::Sender<anyhow::Result<String>>),
    Compact(
        Option<String>,
        oneshot::Sender<anyhow::Result<roder_api::backend::BackendCompaction>>,
    ),
    TerminalRead(oneshot::Sender<anyhow::Result<BackendTerminalFrame>>),
    TerminalInput(BackendTerminalInput, oneshot::Sender<anyhow::Result<()>>),
    TerminalResize(u16, u16, oneshot::Sender<anyhow::Result<()>>),
    Shutdown(oneshot::Sender<anyhow::Result<()>>),
    Archive(oneshot::Sender<anyhow::Result<()>>),
    Approve(String, bool, oneshot::Sender<anyhow::Result<()>>),
    Answer(
        String,
        Vec<(String, String)>,
        oneshot::Sender<anyhow::Result<()>>,
    ),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SelectedBackendModel {
    pub provider: String,
    pub model: String,
    pub reasoning: String,
}

type ModelSelectionReply = oneshot::Sender<anyhow::Result<SelectedBackendModel>>;

#[derive(Clone)]
pub(super) enum PendingRequest {
    Approval(roder_api::events::ApprovalRequested),
    Question(roder_api::events::UserInputRequested),
}
impl PendingRequest {
    fn thread_id(&self) -> &str {
        match self {
            Self::Approval(a) => &a.thread_id,
            Self::Question(q) => &q.thread_id,
        }
    }
}
type RequestRoutes = RwLock<HashMap<String, PendingRequest>>;

pub(crate) struct AgentBackendBridge {
    backend: Arc<dyn AgentBackend>,
    runtime: Arc<Runtime>,
    threads: RwLock<HashMap<String, ThreadHandle>>,
    request_routes: Arc<RequestRoutes>,
    selected_model: RwLock<Option<SelectedBackendModel>>,
    model_catalog: RwLock<Option<catalog::BackendModelCatalog>>,
    terminal_lifecycle: Mutex<()>,
}

impl AgentBackendBridge {
    pub fn new(backend: Arc<dyn AgentBackend>, runtime: Arc<Runtime>) -> Self {
        Self {
            backend,
            runtime,
            threads: RwLock::new(HashMap::new()),
            request_routes: Arc::new(RwLock::new(HashMap::new())),
            selected_model: RwLock::new(None),
            model_catalog: RwLock::new(None),
            terminal_lifecycle: Mutex::new(()),
        }
    }

    pub(crate) async fn has_work_for_update(&self) -> bool {
        if !self.request_routes.read().await.is_empty() {
            return true;
        }
        for handle in self.threads.read().await.values() {
            let thread = handle.thread.read().await;
            if thread.status.active_turn_id.is_some() || thread.status.kind != "idle" {
                return true;
            }
        }
        false
    }
    pub(crate) async fn thread_mode(&self, id: &str) -> Option<PolicyMode> {
        self.threads
            .read()
            .await
            .get(id)
            .and_then(|thread| thread.policy_mode)
    }
    pub(crate) async fn set_thread_mode(&self, id: &str, mode: PolicyMode) -> bool {
        let mut threads = self.threads.write().await;
        let Some(thread) = threads.get_mut(id) else {
            return false;
        };
        thread.policy_mode = Some(mode);
        true
    }
    pub(crate) async fn has_thread(&self, id: &str) -> bool {
        self.threads.read().await.contains_key(id)
    }
    pub(crate) async fn pending_prompts(
        &self,
        id: &str,
    ) -> (
        Vec<roder_api::events::ApprovalRequested>,
        Vec<roder_api::events::UserInputRequested>,
    ) {
        let mut approvals = Vec::new();
        let mut inputs = Vec::new();
        for entry in self
            .request_routes
            .read()
            .await
            .values()
            .filter(|r| r.thread_id() == id)
        {
            match entry {
                PendingRequest::Approval(a) => approvals.push(a.clone()),
                PendingRequest::Question(q) => inputs.push(q.clone()),
            }
        }
        approvals.sort_by_key(|a| a.timestamp);
        inputs.sort_by_key(|q| q.timestamp);
        (approvals, inputs)
    }
    pub(crate) fn backend_id(&self) -> &'static str {
        self.backend.id()
    }

    pub(crate) async fn list_commands(
        &self,
        thread_id: &str,
    ) -> anyhow::Result<Vec<roder_protocol::CommandDescriptor>> {
        let commands = self.command(thread_id, Command::ListCommands).await?;
        Ok(commands
            .into_iter()
            .map(|command| roder_protocol::CommandDescriptor {
                name: command.name,
                description: command.description,
                argument_hint: None,
                source: format!("{}:{}", self.backend.id(), command.source),
                model: None,
                agent: None,
                has_shell_includes: false,
                has_url_includes: false,
                workflow: false,
            })
            .collect())
    }

    pub async fn handle(&self, req: &JsonRpcRequest) -> Option<Result<Value, JsonRpcError>> {
        let params = req.params.clone().unwrap_or(Value::Null);
        let method = req.method.as_str();
        let result = match method {
            "thread/resume" if self.backend.supports_thread_lifecycle() => {
                self.resume_backend(params).await
            }
            "thread/unload" if self.backend.supports_thread_lifecycle() => {
                self.unload_backend(params).await
            }
            "thread/history/read" if self.backend.supports_thread_lifecycle() => {
                self.backend_history(params).await
            }
            _ if method.starts_with("thread/terminal/") && self.backend.has_terminal() => {
                return self
                    .handle_terminal(method, params)
                    .await
                    .map(|result| result.map_err(backend_rpc_error));
            }
            "initialize" => self.initialize().await,
            "model/list" => self.models().await,
            "providers/list" => self.providers().await,
            "providers/select" | "model/select" => self.select_model(&req.method, params).await,
            "thread/start" => self.start(params).await,
            "thread/resume" => Err(anyhow::anyhow!(
                "thread/resume is unsupported by this backend"
            )),
            "thread/history/read" => Err(anyhow::anyhow!(
                "thread/history/read is unsupported by this backend"
            )),
            "thread/read" => self.read(params).await,
            "thread/branch" => self.branch_backend(params).await,
            "thread/branch_points" => self.branch_points(params).await,
            "thread/session_entries" => self.session_entries(params).await,
            "thread/rename" => self.rename_backend(params).await,
            "thread/stats" => self.backend_stats(params).await,
            "thread/automation_settings" => self.automation_settings(params).await,
            "thread/set_automation_settings" => self.set_automation_settings(params).await,
            "thread/queue_modes" => self.queue_modes(params).await,
            "thread/set_queue_modes" => self.set_queue_modes(params).await,
            "thread/export" => self.export_backend(params).await,
            "thread/compact" => self.compact_backend(params).await,
            "thread/archive" => self.archive(params).await,
            "thread/delete" | "thread/move" | "thread/side/start" | "thread/side/end" => Err(
                anyhow::anyhow!("{} is unsupported by this backend", req.method),
            ),
            "thread/list" => self.list(params).await,
            "turn/start" => self.turn_start(params).await,
            "turn/steer" => self.turn_steer(params).await,
            "turn/follow_up" => self.turn_follow_up(params).await,
            "turn/clear_queue" => self.clear_turn_queue(params).await,
            "turn/abort_retry" => self.abort_turn_retry(params).await,
            "turn/interrupt" => self.turn_interrupt(params).await,
            "thread/resolve_approval" => self.approve(params).await,
            "thread/resolve_user_input" => self.answer(params).await,
            _ => return None,
        };
        Some(result.map_err(backend_rpc_error))
    }

    pub(super) async fn command<T>(
        &self,
        thread_id: &str,
        make: impl FnOnce(oneshot::Sender<anyhow::Result<T>>) -> Command,
    ) -> anyhow::Result<T> {
        let handle = self
            .threads
            .read()
            .await
            .get(thread_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("unknown backend thread {thread_id}"))?;
        let (tx, rx) = oneshot::channel();
        let disconnected =
            || anyhow::anyhow!("backend session disconnected; use thread/resume before retrying");
        handle
            .commands
            .send(make(tx))
            .await
            .map_err(|_| disconnected())?;
        rx.await.map_err(|_| disconnected())?
    }
}

mod automation;
mod branch;
mod catalog;
mod compaction;
mod events;
mod events_history;
mod export;
mod follow_up;
mod handlers;
mod model_ref;
mod queue;
mod rename;
mod session;
use session::backend_message;
mod stats;
mod terminal;
mod turns;

fn backend_rpc_error(err: anyhow::Error) -> JsonRpcError {
    JsonRpcError {
        code: -32000,
        message: format!("{err:#}"),
        data: None,
    }
}
