//! Maps Roder's app-server methods and events to a complete agent backend.
//! Clients keep using the Roder protocol regardless of who runs the agent.

use std::collections::HashMap;
use std::sync::Arc;

use roder_api::backend::{
    AgentBackend, AgentBackendSession, BackendAutomation, BackendAutomationUpdate,
    BackendBranchPoint, BackendCommand, BackendHistoryItem, BackendQueueModes,
    BackendQueueModesUpdate, BackendQueuedText, BackendSessionEntries, BackendSessionStats,
    BackendStart, BackendTerminalFrame, BackendTerminalInput, QueuedInputDisposition,
};
use roder_api::events::{ApprovalResolved, RoderEvent, UserInputResolved};
use roder_api::inference_routing::ModelSelectionMode;
use roder_api::policy_mode::PolicyMode;
use roder_api::transcript::UserMessage;
use roder_core::Runtime;
use roder_protocol::{
    Item, JsonRpcError, JsonRpcRequest, Thread, ThreadItemStatus, ThreadReadParams,
    ThreadReadResult, ThreadStartParams, ThreadStartResult, ThreadStatus, Turn, TurnInputItem,
    TurnInterruptParams, TurnInterruptResult, TurnStartParams, TurnStartResult, TurnSteerParams,
};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio::sync::{Mutex, RwLock, mpsc, oneshot};

#[derive(Clone)]
struct ThreadHandle {
    thread: Arc<RwLock<Thread>>,
    commands: mpsc::Sender<Command>,
    ephemeral: bool,
}

enum Command {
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
    SelectModel(String, String, ModelSelectionReply),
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

type ModelSelectionReply = oneshot::Sender<anyhow::Result<(String, String)>>;

pub(crate) struct AgentBackendBridge {
    backend: Arc<dyn AgentBackend>,
    runtime: Arc<Runtime>,
    threads: RwLock<HashMap<String, ThreadHandle>>,
    request_routes: Arc<RwLock<HashMap<String, String>>>,
    selected_model: RwLock<Option<(String, String)>>,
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
            terminal_lifecycle: Mutex::new(()),
        }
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

    async fn start(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadStartParams = serde_json::from_value(params)?;
        let _terminal_lifecycle = if self.backend.has_terminal() {
            Some(self.terminal_lifecycle.lock().await)
        } else {
            None
        };
        let cwd = params
            .cwd
            .as_deref()
            .map(std::path::PathBuf::from)
            .unwrap_or(std::env::current_dir()?);
        anyhow::ensure!(
            !self.backend.has_terminal() || cwd.is_absolute(),
            "Claude Code requires an absolute working directory",
        );
        let selected = self.selected_model.read().await.clone();
        let reasoning = if self.backend.id() == "pi" {
            params.reasoning.clone().or_else(|| {
                selected.as_ref().and_then(|(model, reasoning)| {
                    params
                        .model
                        .as_ref()
                        .is_none_or(|chosen| chosen == model)
                        .then(|| reasoning.clone())
                })
            })
        } else {
            None
        };
        let selected = selected.map(|(model, _)| model);
        let model = if self.backend.has_terminal() {
            self.terminal_start_model(&params)?.or(selected)
        } else {
            params.model.clone().or(selected)
        };
        let workspace_id = params.workspace_id.clone();
        let root_id = params.root_id.clone().unwrap_or_default();
        let (thread, reasoning) = self
            .connect(
                BackendStart {
                    cwd: cwd.clone(),
                    model: model.clone(),
                    resume_thread: None,
                    policy_mode: self.runtime.status().await.policy_mode,
                },
                workspace_id.clone(),
                root_id.clone(),
                reasoning,
                params.ephemeral,
            )
            .await?;
        Ok(serde_json::to_value(ThreadStartResult {
            model: thread.model.clone(),
            model_provider: self.backend.id().to_owned(),
            reasoning,
            selection_mode: thread.selection_mode.clone(),
            cwd: thread.cwd.clone(),
            workspace_id,
            root_id,
            thread,
        })?)
    }

    async fn connect(
        &self,
        start: BackendStart,
        workspace_id: String,
        root_id: String,
        reasoning: Option<String>,
        ephemeral: bool,
    ) -> anyhow::Result<(Thread, String)> {
        let mut session = if ephemeral {
            self.backend.connect_ephemeral(start.clone()).await?
        } else {
            self.backend.connect(start.clone()).await?
        };
        if reasoning.is_some() {
            session.select_model(None, reasoning).await?;
        }
        let id = session.thread_id().to_owned();
        anyhow::ensure!(
            start
                .resume_thread
                .as_ref()
                .is_none_or(|wanted| wanted == &id),
            "backend did not return the requested thread"
        );
        Ok(self
            .register_session(session, start.cwd, workspace_id, root_id, None, ephemeral)
            .await)
    }

    async fn register_session(
        &self,
        session: Box<dyn AgentBackendSession>,
        cwd: std::path::PathBuf,
        workspace_id: String,
        root_id: String,
        parent_thread_id: Option<String>,
        ephemeral: bool,
    ) -> (Thread, String) {
        let id = session.thread_id().to_owned();
        let reasoning = session.reasoning().to_owned();
        let mut thread = self.thread_from_snapshot(&id, session.model(), session.snapshot());
        if thread.cwd.is_empty() {
            thread.cwd = cwd.display().to_string();
        }
        thread.workspace_id = Some(workspace_id);
        thread.root_id = Some(root_id);
        if parent_thread_id.is_some() {
            thread.parent_thread_id = parent_thread_id;
        }
        let state = Arc::new(RwLock::new(thread.clone()));
        let (tx, rx) = mpsc::channel(32);
        self.threads.write().await.insert(
            id,
            ThreadHandle {
                thread: state.clone(),
                commands: tx,
                ephemeral,
            },
        );
        tokio::spawn(run_session(
            session,
            rx,
            state,
            self.runtime.clone(),
            self.request_routes.clone(),
            ephemeral,
        ));
        (thread, reasoning)
    }

    fn thread_from_snapshot(
        &self,
        id: &str,
        model: &str,
        snapshot: roder_api::backend::BackendThreadSnapshot,
    ) -> Thread {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let history = snapshot
            .turns
            .into_iter()
            .map(|turn| Turn {
                id: turn.id,
                items: turn
                    .items
                    .into_iter()
                    .map(|item| match item {
                        BackendHistoryItem::User { id, text, images } => Item::UserMessage {
                            id,
                            text,
                            images,
                            status: None,
                        },
                        BackendHistoryItem::Agent { id, text } => Item::AgentMessage {
                            id,
                            text,
                            phase: None,
                            status: Some(ThreadItemStatus::Completed),
                        },
                        BackendHistoryItem::Reasoning { id, text } => Item::Reasoning {
                            id,
                            summary: Vec::new(),
                            content: vec![text],
                            status: Some(ThreadItemStatus::Completed),
                        },
                        BackendHistoryItem::Compaction { id, summary } => Item::Compaction {
                            id,
                            summary,
                            status: Some(ThreadItemStatus::Completed),
                        },
                        BackendHistoryItem::Tool {
                            id,
                            name,
                            input,
                            output,
                            status,
                        } => Item::ToolExecution {
                            tool_call_id: id.clone(),
                            id,
                            tool_name: name,
                            output,
                            status: if status == "failed" {
                                ThreadItemStatus::Failed
                            } else {
                                ThreadItemStatus::Completed
                            },
                            input,
                            error: None,
                        },
                        BackendHistoryItem::Other { id, payload } => Item::Raw {
                            id,
                            payload,
                            status: Some(ThreadItemStatus::Completed),
                        },
                    })
                    .collect(),
                items_view: "full".into(),
                status: turn.status,
                error: None,
                started_at: turn.started_at,
                completed_at: turn.completed_at,
                duration_ms: None,
                usage: turn.usage,
                finish_reason: None,
            })
            .collect::<Vec<_>>();
        let mut usage = roder_api::thread::ThreadUsageMetadata::default();
        for turn in &history {
            if let Some(tokens) = &turn.usage {
                usage.add_turn_token_usage(&turn.id, tokens);
            }
        }
        Thread {
            id: id.into(),
            preview: snapshot.preview,
            model_provider: self.backend.id().into(),
            model: model.into(),
            selection_mode: snapshot
                .reasoning
                .map(|level| ModelSelectionMode::manual(self.backend.id(), model, Some(level))),
            created_at: if snapshot.created_at == 0 {
                now
            } else {
                snapshot.created_at
            },
            updated_at: if snapshot.updated_at == 0 {
                now
            } else {
                snapshot.updated_at
            },
            status: ThreadStatus {
                kind: "idle".into(),
                active_turn_id: None,
                active_flags: vec![],
            },
            cwd: snapshot.cwd,
            workspace_id: None,
            root_id: None,
            name: snapshot.name,
            message_count: Some(history.len().try_into().unwrap_or(u32::MAX)),
            turns: Some(history),
            usage: (!usage.is_empty()).then_some(usage),
            tool_allowlist: vec![],
            service_tier: None,
            developer_instructions: None,
            external_tools: vec![],
            runner: None,
            parent_thread_id: snapshot.parent_thread_id,
            workspace_fork: None,
        }
    }

    async fn read(&self, params: Value) -> anyhow::Result<Value> {
        let params: ThreadReadParams = serde_json::from_value(params)?;
        let active = self.threads.read().await.get(&params.thread_id).cloned();
        let thread = match active {
            Some(handle) => handle.thread.read().await.clone(),
            None => match self
                .backend
                .read_saved_thread(std::env::current_dir()?, &params.thread_id)
                .await?
            {
                Some(entry) => self.thread_from_snapshot(&entry.id, &entry.model, entry.snapshot),
                None => self.ensure_backend_connected(&params.thread_id).await?,
            },
        };
        Ok(serde_json::to_value(ThreadReadResult {
            thread: Some(thread),
            lifecycle: Default::default(),
        })?)
    }

    async fn ensure_backend_connected(&self, id: &str) -> anyhow::Result<Thread> {
        let _lifecycle = self.terminal_lifecycle.lock().await;
        let active = self.threads.read().await.get(id).cloned();
        if let Some(handle) = &active
            && !handle.commands.is_closed()
        {
            return Ok(handle.thread.read().await.clone());
        }
        let (workspace_id, root_id, parent_thread_id) = match active {
            Some(handle) => {
                anyhow::ensure!(
                    !handle.ephemeral,
                    "an ephemeral backend session cannot be resumed after disconnecting"
                );
                let thread = handle.thread.read().await;
                (
                    thread.workspace_id.clone().unwrap_or_default(),
                    thread.root_id.clone().unwrap_or_default(),
                    thread.parent_thread_id.clone(),
                )
            }
            None => (String::new(), String::new(), None),
        };
        let start = BackendStart {
            cwd: std::env::current_dir()?,
            model: None,
            resume_thread: Some(id.into()),
            policy_mode: self.runtime.status().await.policy_mode,
        };
        self.connect(start, workspace_id, root_id, parent_thread_id, false)
            .await
            .map(|(thread, _)| thread)
    }

    async fn archive(&self, params: Value) -> anyhow::Result<Value> {
        let params: roder_protocol::ThreadArchiveParams = serde_json::from_value(params)?;
        self.ensure_backend_connected(&params.thread_id).await?;
        self.command(&params.thread_id, Command::Archive).await?;
        self.threads.write().await.remove(&params.thread_id);
        Ok(serde_json::to_value(roder_protocol::ThreadArchiveResult {
            thread_id: params.thread_id,
            archived: true,
        })?)
    }

    async fn list(&self, params: Value) -> anyhow::Result<Value> {
        let params: roder_protocol::ThreadListParams = serde_json::from_value(params)?;
        let stored = self
            .backend
            .list_threads(std::env::current_dir()?, params.limit)
            .await?;
        let handles = self
            .threads
            .read()
            .await
            .values()
            .cloned()
            .collect::<Vec<_>>();
        let mut data = stored
            .into_iter()
            .map(|entry| {
                let snapshot = entry.snapshot;
                let selection_mode = snapshot.reasoning.map(|level| {
                    ModelSelectionMode::manual(self.backend.id(), &entry.model, Some(level))
                });
                Thread {
                    id: entry.id,
                    preview: snapshot.preview,
                    model_provider: self.backend.id().into(),
                    model: entry.model,
                    selection_mode,
                    created_at: snapshot.created_at,
                    updated_at: snapshot.updated_at,
                    status: ThreadStatus {
                        kind: "idle".into(),
                        active_turn_id: None,
                        active_flags: vec![],
                    },
                    cwd: snapshot.cwd,
                    workspace_id: None,
                    root_id: None,
                    name: snapshot.name,
                    message_count: (!snapshot.turns.is_empty())
                        .then_some(snapshot.turns.len().try_into().unwrap_or(u32::MAX)),
                    turns: None,
                    usage: None,
                    tool_allowlist: vec![],
                    service_tier: None,
                    developer_instructions: None,
                    external_tools: vec![],
                    runner: None,
                    parent_thread_id: snapshot.parent_thread_id,
                    workspace_fork: None,
                }
            })
            .collect::<Vec<_>>();
        for handle in handles {
            let active = handle.thread.read().await.clone();
            if let Some(existing) = data.iter_mut().find(|thread| thread.id == active.id) {
                *existing = active;
            } else {
                data.push(active);
            }
        }
        data.sort_by_key(|b| std::cmp::Reverse(b.updated_at));
        if let Some(limit) = params.limit {
            data.truncate(limit);
        }
        Ok(json!({"data":data,"nextCursor":null,"backwardsCursor":null}))
    }

    async fn turn_start(&self, params: Value) -> anyhow::Result<Value> {
        let params: TurnStartParams = serde_json::from_value(params)?;
        if self.backend.has_terminal() {
            anyhow::ensure!(
                params.input.iter().all(|item| item.kind == "text"
                    && item.path.is_none()
                    && item.image_url.is_none())
                    && params.developer_context.is_none()
                    && params.mcp_auth_token.is_none()
                    && params.service_tier.is_none()
                    && !params.task_ledger_required,
                "Claude Code turn/start accepts text prompts; use the terminal for native attachments and configuration"
            );
        }
        let message = backend_message(params.prompt, params.input)?;
        let selected = if self.backend.has_terminal() || self.backend.id() == "pi" {
            None
        } else {
            self.selected_model.read().await.clone()
        };
        let model = params
            .model
            .or_else(|| selected.as_ref().map(|(model, _)| model.clone()));
        let reasoning = params
            .reasoning
            .or_else(|| selected.map(|(_, reasoning)| reasoning));
        // A branch reads the source from disk. Serialize prompt submission so
        // it cannot race the branch's idle-state check.
        let _lifecycle = self.terminal_lifecycle.lock().await;
        let turn_id = self
            .command(&params.thread_id, |tx| {
                Command::Send(message, params.policy_mode, model, reasoning, tx)
            })
            .await?;
        Ok(serde_json::to_value(TurnStartResult { turn_id })?)
    }

    async fn turn_steer(&self, params: Value) -> anyhow::Result<Value> {
        anyhow::ensure!(
            !self.backend.has_terminal(),
            "use terminal input for native Claude Code steering"
        );
        let params: TurnSteerParams = serde_json::from_value(params)?;
        let message = backend_message(params.prompt, params.input)?;
        let turn_id = self
            .command(&params.thread_id, |tx| {
                Command::Steer(params.expected_turn_id, message, tx)
            })
            .await?;
        Ok(json!({"turnId":turn_id}))
    }

    async fn turn_interrupt(&self, params: Value) -> anyhow::Result<Value> {
        let params: TurnInterruptParams = serde_json::from_value(params)?;
        let cleared = self
            .command(&params.thread_id, |reply| {
                Command::Interrupt(params.turn_id.clone(), reply)
            })
            .await?;
        Ok(serde_json::to_value(TurnInterruptResult {
            turn_id: params.turn_id,
            cleared_queue: (!cleared.is_empty()).then_some(cleared),
        })?)
    }

    async fn approve(&self, params: Value) -> anyhow::Result<Value> {
        let id = params["approvalId"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("missing approvalId"))?;
        let thread_id = self
            .request_routes
            .read()
            .await
            .get(id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("approval request expired"))?;
        let approved = params["approved"].as_bool().unwrap_or(false);
        self.command(&thread_id, |tx| {
            Command::Approve(id.to_owned(), approved, tx)
        })
        .await?;
        Ok(json!({"resolved":true}))
    }

    async fn answer(&self, params: Value) -> anyhow::Result<Value> {
        let id = params["requestId"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("missing requestId"))?;
        let thread_id = self
            .request_routes
            .read()
            .await
            .get(id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("question request expired"))?;
        let answers = params["answers"]
            .as_object()
            .map(|answers| {
                answers
                    .iter()
                    .filter_map(|(key, value)| {
                        value
                            .as_str()
                            .map(|answer| (key.clone(), answer.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.command(&thread_id, |tx| Command::Answer(id.to_owned(), answers, tx))
            .await?;
        Ok(json!({"resolved":true}))
    }

    async fn command<T>(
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
mod export;
mod follow_up;
mod queue;
mod rename;
mod session;
mod stats;
mod terminal;

fn backend_rpc_error(err: anyhow::Error) -> JsonRpcError {
    JsonRpcError {
        code: -32000,
        message: format!("{err:#}"),
        data: None,
    }
}
use session::{backend_message, run_session};
