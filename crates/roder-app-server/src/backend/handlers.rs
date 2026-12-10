use std::sync::Arc;

use roder_api::BACKEND_PI;
use roder_api::backend::{AgentBackendSession, BackendHistoryItem, BackendStart};
use roder_api::inference_routing::ModelSelectionMode;
use roder_protocol::{
    Item, ModelSelectChoice, Thread, ThreadItemStatus, ThreadReadParams, ThreadReadResult,
    ThreadStartParams, ThreadStartResult, ThreadStatus, Turn,
};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio::sync::{RwLock, mpsc};

use super::model_ref::{parse_backend_selection, split_backend_model, wire_model};
use super::session::run_session;
use super::{AgentBackendBridge, Command, ThreadHandle};

impl AgentBackendBridge {
    pub(super) async fn start(&self, params: Value) -> anyhow::Result<Value> {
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
        let (requested_provider, requested_model, selection_reasoning) =
            if self.backend.has_terminal() {
                let (model, reasoning) = self.terminal_start_selection(&params)?;
                (None, model, reasoning)
            } else {
                match &params.selection {
                    Some(ModelSelectChoice::Manual {
                        backend,
                        provider,
                        model,
                        reasoning,
                    }) => {
                        let (p, m) = parse_backend_selection(
                            self.backend.id(),
                            backend.clone(),
                            Some(provider.clone()),
                            model.clone(),
                        )?;
                        (p, m, reasoning.clone())
                    }
                    Some(ModelSelectChoice::Auto { .. }) => {
                        anyhow::bail!("automatic model routing is unavailable for this backend")
                    }
                    None => {
                        let (p, m) = parse_backend_selection(
                            self.backend.id(),
                            None,
                            params.model_provider.clone(),
                            params.model.clone(),
                        )?;
                        (p, m, None)
                    }
                }
            };
        let reasoning = if self.backend.has_terminal() || self.backend.id() == BACKEND_PI {
            params
                .reasoning
                .clone()
                .or(selection_reasoning)
                .or_else(|| {
                    selected.as_ref().and_then(|entry| {
                        let provider_matches = requested_provider
                            .as_ref()
                            .is_none_or(|provider| provider == &entry.provider);
                        let model_matches = requested_model
                            .as_ref()
                            .is_none_or(|model| model == &entry.model);
                        (provider_matches && model_matches).then(|| entry.reasoning.clone())
                    })
                })
        } else {
            None
        };
        let model = match (requested_provider, requested_model) {
            (Some(provider), Some(model)) => Some(wire_model(self.backend.id(), &provider, &model)),
            (None, Some(model)) => Some(model),
            _ => selected
                .as_ref()
                .map(|entry| wire_model(self.backend.id(), &entry.provider, &entry.model)),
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
            model_provider: thread.model_provider.clone(),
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

    pub(super) async fn register_session(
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
                policy_mode: None,
            },
        );
        tokio::spawn(run_session(
            self.backend.id(),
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
        let (model_provider, model_id) = split_backend_model(self.backend.id(), model, &[]);
        Thread {
            id: id.into(),
            preview: snapshot.preview,
            model_provider: model_provider.clone(),
            model: model_id.clone(),
            selection_mode: snapshot
                .reasoning
                .map(|level| ModelSelectionMode::manual(model_provider, model_id, Some(level))),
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

    pub(super) async fn read(&self, params: Value) -> anyhow::Result<Value> {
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

    pub(super) async fn ensure_backend_connected(&self, id: &str) -> anyhow::Result<Thread> {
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

    pub(super) async fn archive(&self, params: Value) -> anyhow::Result<Value> {
        let params: roder_protocol::ThreadArchiveParams = serde_json::from_value(params)?;
        self.ensure_backend_connected(&params.thread_id).await?;
        self.command(&params.thread_id, Command::Archive).await?;
        self.threads.write().await.remove(&params.thread_id);
        Ok(serde_json::to_value(roder_protocol::ThreadArchiveResult {
            thread_id: params.thread_id,
            archived: true,
        })?)
    }

    pub(super) async fn list(&self, params: Value) -> anyhow::Result<Value> {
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
                let (model_provider, model_id) =
                    split_backend_model(self.backend.id(), &entry.model, &[]);
                let selection_mode = snapshot.reasoning.map(|level| {
                    ModelSelectionMode::manual(&model_provider, &model_id, Some(level))
                });
                Thread {
                    id: entry.id,
                    preview: snapshot.preview,
                    model_provider,
                    model: model_id,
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
}
