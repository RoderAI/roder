use super::*;

pub(super) struct FinalEngine {
    pub(super) requests: Mutex<usize>,
}

pub(super) struct ToolScriptEngine {
    pub(super) requests: Mutex<usize>,
}

#[derive(Default)]
pub(super) struct MockRunnerState {
    pub(super) files: Mutex<HashMap<String, Vec<u8>>>,
    pub(super) created: Mutex<usize>,
    pub(super) resumed: Mutex<usize>,
    pub(super) closed: Mutex<usize>,
    pub(super) close_failures_remaining: Mutex<usize>,
    pub(super) commands: Mutex<Vec<RunnerCommandRequest>>,
    pub(super) default_workspace: Mutex<Option<String>>,
    pub(super) create_started: tokio::sync::Notify,
    pub(super) create_delay_ms: AtomicU64,
    pub(super) create_failures_remaining: Mutex<usize>,
    pub(super) synchronize_reads: AtomicBool,
    pub(super) reads_started: AtomicU64,
    pub(super) first_read_started: tokio::sync::Notify,
    pub(super) second_read_started: tokio::sync::Notify,
    pub(super) pause_first_read: AtomicBool,
    pub(super) release_first_read: tokio::sync::Notify,
    pub(super) workspace_leases_enabled: AtomicBool,
    pub(super) workspace_lease_lock: Arc<tokio::sync::Mutex<()>>,
    pub(super) workspace_lease_acquire_delay_ms: AtomicU64,
    pub(super) workspace_lease_requests: Mutex<Vec<RunnerWorkspaceExecutionLeaseRequest>>,
    pub(super) workspace_lease_acquisitions: AtomicU64,
    pub(super) workspace_lease_releases: AtomicU64,
    pub(super) workspace_lease_lost: AtomicBool,
    pub(super) workspace_lease_lost_notify: tokio::sync::Notify,
}

#[derive(Clone, Default)]
pub(super) struct MockRunnerProvider {
    pub(super) state: Arc<MockRunnerState>,
}

pub(super) struct MockRunnerToolContributor {
    pub(super) state: Arc<MockRunnerState>,
}

pub(super) struct MockRunnerWriteTool {
    pub(super) state: Arc<MockRunnerState>,
}

pub(super) struct MockRunnerReadTool {
    pub(super) state: Arc<MockRunnerState>,
}

#[async_trait::async_trait]
impl InferenceEngine for FinalEngine {
    fn id(&self) -> InferenceEngineId {
        PROVIDER_MOCK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(Vec::new())
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        _request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        *self.requests.lock().unwrap() += 1;
        Ok(Box::pin(stream::iter(vec![
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: "done".to_string(),
                phase: None,
            })),
            Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("stop".to_string()),
                provider_response_id: Some("resp".to_string()),
            })),
        ])))
    }
}

#[async_trait::async_trait]
impl InferenceEngine for ToolScriptEngine {
    fn id(&self) -> InferenceEngineId {
        PROVIDER_MOCK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(Vec::new())
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        _request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let mut requests = self.requests.lock().unwrap();
        *requests += 1;
        let index = *requests;
        drop(requests);
        let events = match index {
            1 => vec![
                Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                    id: "write".to_string(),
                    name: "write_file".to_string(),
                    arguments: r#"{"path":"out.txt","content":"hello from runner"}"#.to_string(),
                })),
                Ok(InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("tool_calls".to_string()),
                    provider_response_id: Some("resp-write".to_string()),
                })),
            ],
            2 => vec![
                Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                    id: "read".to_string(),
                    name: "read_file".to_string(),
                    arguments: r#"{"path":"out.txt"}"#.to_string(),
                })),
                Ok(InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("tool_calls".to_string()),
                    provider_response_id: Some("resp-read".to_string()),
                })),
            ],
            _ => vec![
                Ok(InferenceEvent::MessageDelta(MessageDelta {
                    text: "runner workflow complete".to_string(),
                    phase: None,
                })),
                Ok(InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("stop".to_string()),
                    provider_response_id: Some("resp-final".to_string()),
                })),
            ],
        };
        Ok(Box::pin(stream::iter(events)))
    }
}

#[async_trait::async_trait]
impl RemoteRunnerProvider for MockRunnerProvider {
    fn id(&self) -> RemoteRunnerProviderId {
        "mock-hosted".to_string()
    }

    fn capabilities(&self) -> RunnerCapabilities {
        RunnerCapabilities {
            command_exec: true,
            file_read: true,
            file_write: true,
            port_preview: true,
            snapshots: true,
            cancellation: true,
            artifact_export: true,
            mounts: Default::default(),
            pausable: true,
            detachable: true,
        }
    }

    fn default_workspace(&self) -> Option<String> {
        self.state.default_workspace.lock().unwrap().clone()
    }

    async fn create_session(
        &self,
        destination: RunnerDestination,
    ) -> anyhow::Result<Arc<dyn RemoteRunnerSession>> {
        *self.state.created.lock().unwrap() += 1;
        self.state.create_started.notify_waiters();
        let delay_ms = self.state.create_delay_ms.load(Ordering::SeqCst);
        if delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        }
        let should_fail = {
            let mut remaining = self.state.create_failures_remaining.lock().unwrap();
            if *remaining == 0 {
                false
            } else {
                *remaining -= 1;
                true
            }
        };
        if should_fail {
            anyhow::bail!("mock runner creation failed");
        }
        Ok(Arc::new(MockRunnerSession {
            state: self.state.clone(),
            destination_id: destination.id,
            session_id: "mock-session".to_string(),
            paused: std::sync::atomic::AtomicBool::new(false),
        }))
    }

    async fn resume_session(
        &self,
        state: RunnerSessionState,
    ) -> anyhow::Result<Arc<dyn RemoteRunnerSession>> {
        *self.state.resumed.lock().unwrap() += 1;
        Ok(Arc::new(MockRunnerSession {
            state: self.state.clone(),
            destination_id: state.destination_id,
            session_id: state.session_id,
            paused: std::sync::atomic::AtomicBool::new(false),
        }))
    }
}

pub(super) struct MockRunnerSession {
    pub(super) state: Arc<MockRunnerState>,
    pub(super) destination_id: String,
    pub(super) session_id: String,
    pub(super) paused: std::sync::atomic::AtomicBool,
}

pub(super) struct MockWorkspaceExecutionLease {
    pub(super) state: Arc<MockRunnerState>,
    pub(super) guard: Option<tokio::sync::OwnedMutexGuard<()>>,
}

#[async_trait::async_trait]
impl RemoteWorkspaceExecutionLease for MockWorkspaceExecutionLease {
    async fn wait_lost(&self) -> anyhow::Result<()> {
        loop {
            let lost = self.state.workspace_lease_lost_notify.notified();
            if self.state.workspace_lease_lost.load(Ordering::SeqCst) {
                anyhow::bail!("mock provider dropped the workspace execution lease");
            }
            lost.await;
        }
    }

    async fn release(mut self: Box<Self>) -> anyhow::Result<()> {
        self.guard.take();
        self.state
            .workspace_lease_releases
            .fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[async_trait::async_trait]
impl RemoteRunnerSession for MockRunnerSession {
    fn state(&self) -> RunnerSessionState {
        RunnerSessionState {
            provider_id: "mock-hosted".to_string(),
            session_id: self.session_id.clone(),
            destination_id: self.destination_id.clone(),
            snapshot: None,
            metadata: serde_json::json!({
                "mock": true,
                "paused": self.paused.load(std::sync::atomic::Ordering::SeqCst),
            }),
        }
    }

    async fn acquire_workspace_execution_lease(
        &self,
        request: RunnerWorkspaceExecutionLeaseRequest,
    ) -> anyhow::Result<Option<Box<dyn RemoteWorkspaceExecutionLease>>> {
        if !self.state.workspace_leases_enabled.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let delay_ms = self
            .state
            .workspace_lease_acquire_delay_ms
            .load(Ordering::SeqCst);
        if delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        }
        let guard = self.state.workspace_lease_lock.clone().lock_owned().await;
        self.state
            .workspace_lease_requests
            .lock()
            .unwrap()
            .push(request);
        self.state
            .workspace_lease_acquisitions
            .fetch_add(1, Ordering::SeqCst);
        Ok(Some(Box::new(MockWorkspaceExecutionLease {
            state: self.state.clone(),
            guard: Some(guard),
        })))
    }

    async fn pause(&self) -> anyhow::Result<RunnerSessionState> {
        self.paused.store(true, std::sync::atomic::Ordering::SeqCst);
        Ok(self.state())
    }

    async fn resume(&self) -> anyhow::Result<RunnerSessionState> {
        self.paused
            .store(false, std::sync::atomic::Ordering::SeqCst);
        Ok(self.state())
    }

    async fn detach(&self) -> anyhow::Result<RunnerSessionState> {
        Ok(self.state())
    }

    async fn run_command(
        &self,
        request: RunnerCommandRequest,
    ) -> anyhow::Result<RunnerCommandResult> {
        self.state.commands.lock().unwrap().push(request.clone());
        Ok(RunnerCommandResult {
            command_id: request.command_id,
            exit_code: Some(0),
            stdout: "command ok\n".to_string(),
            stderr: String::new(),
        })
    }

    async fn cancel_command(&self, _command_id: &RunnerCommandId) -> anyhow::Result<bool> {
        Ok(true)
    }

    async fn read_file(
        &self,
        request: RunnerFileReadRequest,
    ) -> anyhow::Result<RunnerFileReadResult> {
        let key = request.path.to_string_lossy().to_string();
        let contents = self
            .state
            .files
            .lock()
            .unwrap()
            .get(&key)
            .cloned()
            .unwrap_or_default();
        if self.state.synchronize_reads.load(Ordering::SeqCst) {
            let second_read_started = self.state.second_read_started.notified();
            let read_index = self.state.reads_started.fetch_add(1, Ordering::SeqCst);
            self.state.first_read_started.notify_waiters();
            if read_index == 0 {
                if self.state.pause_first_read.load(Ordering::SeqCst) {
                    self.state.release_first_read.notified().await;
                }
                let _ = tokio::time::timeout(Duration::from_millis(250), second_read_started).await;
            } else if read_index == 1 {
                self.state.second_read_started.notify_waiters();
            }
        }
        Ok(RunnerFileReadResult {
            path: request.path,
            contents,
        })
    }

    async fn write_file(&self, request: RunnerFileWriteRequest) -> anyhow::Result<()> {
        self.state
            .files
            .lock()
            .unwrap()
            .insert(request.path.to_string_lossy().to_string(), request.contents);
        Ok(())
    }

    async fn expose_port(&self, request: RunnerPortRequest) -> anyhow::Result<RunnerPortResult> {
        Ok(RunnerPortResult {
            port: request.port,
            url: Some(format!("https://mock.runner/{}", request.port)),
        })
    }

    async fn snapshot(&self) -> anyhow::Result<Option<RunnerSnapshotRef>> {
        Ok(Some(RunnerSnapshotRef {
            provider_id: "mock-hosted".to_string(),
            snapshot_id: "snap-1".to_string(),
            metadata: serde_json::json!({ "kind": "mock" }),
        }))
    }

    async fn close(&self) -> anyhow::Result<()> {
        *self.state.closed.lock().unwrap() += 1;
        let mut failures = self.state.close_failures_remaining.lock().unwrap();
        if *failures > 0 {
            *failures -= 1;
            anyhow::bail!("test close failure");
        }
        Ok(())
    }
}

impl ToolContributor for MockRunnerToolContributor {
    fn id(&self) -> ToolProviderId {
        "mock-runner-tools".to_string()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        registry.register(Arc::new(MockRunnerWriteTool {
            state: self.state.clone(),
        }))?;
        registry.register(Arc::new(MockRunnerReadTool {
            state: self.state.clone(),
        }))
    }
}

#[async_trait::async_trait]
impl ToolExecutor for MockRunnerWriteTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "write_file".to_string(),
            description: "Write a file through the mock runner".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "content": { "type": "string" }
                },
                "required": ["path", "content"]
            }),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        let path = call
            .arguments
            .get("path")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        let content = call
            .arguments
            .get("content")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .as_bytes()
            .to_vec();
        self.state
            .files
            .lock()
            .unwrap()
            .insert(path.clone(), content);
        Ok(ToolResult {
            id: call.id,
            name: call.name,
            text: format!("wrote {path}"),
            data: serde_json::json!({ "path": path }),
            is_error: false,
        })
    }
}

#[async_trait::async_trait]
impl ToolExecutor for MockRunnerReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "read_file".to_string(),
            description: "Read a file through the mock runner".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        let path = call
            .arguments
            .get("path")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        let contents = self
            .state
            .files
            .lock()
            .unwrap()
            .get(&path)
            .cloned()
            .unwrap_or_default();
        let text = String::from_utf8(contents)?;
        Ok(ToolResult {
            id: call.id,
            name: call.name,
            text: text.clone(),
            data: serde_json::json!({ "path": path, "contents": text }),
            is_error: false,
        })
    }
}

/// Serves one scripted event batch per inference round, then a final message.
pub(super) struct ScriptedEngine {
    pub(super) rounds: Mutex<Vec<Vec<InferenceEvent>>>,
}

#[async_trait::async_trait]
impl InferenceEngine for ScriptedEngine {
    fn id(&self) -> InferenceEngineId {
        PROVIDER_MOCK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(Vec::new())
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        _request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let mut rounds = self.rounds.lock().unwrap();
        let events = if rounds.is_empty() {
            vec![
                InferenceEvent::MessageDelta(MessageDelta {
                    text: "done".to_string(),
                    phase: None,
                }),
                InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("stop".to_string()),
                    provider_response_id: Some("resp-final".to_string()),
                }),
            ]
        } else {
            rounds.remove(0)
        };
        Ok(Box::pin(stream::iter(events.into_iter().map(Ok))))
    }
}
