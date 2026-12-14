use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures::stream;
use roder_api::catalog::PROVIDER_MOCK;
use roder_api::events::{EventEnvelope, EventReceiver, ThreadId};
use roder_api::extension::{InferenceEngineId, ToolProviderId};
use roder_api::inference::{
    AgentInferenceRequest, CompletionMetadata, InferenceCapabilities, InferenceEngine,
    InferenceEvent, InferenceEventStream, InferenceProviderContext, InferenceTurnContext,
    MessageDelta, ModelDescriptor, ToolCallCompleted,
};
use roder_api::thread::{ThreadMetadata, ThreadSnapshot, ThreadStore, ThreadStoreFactory};
use roder_api::tools::{
    ToolCall, ToolContributor, ToolExecutionContext, ToolExecutor, ToolRegistry, ToolResult,
    ToolSpec,
};
use roder_app_server::LocalAppClient;
use roder_protocol::{
    JsonRpcRequest, ThreadStartParams, ThreadStartResult, TurnInputItem, TurnStartParams,
    TurnStartResult, WorkspaceCreateParams, WorkspaceCreateResult, WorkspaceRootInput,
};
use serde_json::json;
use tokio::sync::{Mutex, Notify};

pub(crate) struct ToolThenFinalEngine {
    pub(crate) requests: Mutex<Vec<AgentInferenceRequest>>,
}

#[async_trait::async_trait]
impl InferenceEngine for ToolThenFinalEngine {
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
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let mut requests = self.requests.lock().await;
        requests.push(request);
        let request_number = requests.len();
        drop(requests);

        let events = if request_number == 1 {
            vec![
                Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                    id: "call_blocking_echo".to_string(),
                    name: "blocking_echo".to_string(),
                    arguments: json!({ "text": "from tool" }).to_string(),
                })),
                Ok(InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("tool_calls".to_string()),
                    provider_response_id: None,
                })),
            ]
        } else {
            vec![
                Ok(InferenceEvent::MessageDelta(MessageDelta {
                    text: "done".to_string(),
                    phase: None,
                })),
                Ok(InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("stop".to_string()),
                    provider_response_id: None,
                })),
            ]
        };
        Ok(Box::pin(stream::iter(events)))
    }
}

#[derive(Default)]
pub(crate) struct MetadataDroppingThreadStoreFactory {
    pub(crate) snapshots: Arc<Mutex<HashMap<String, ThreadSnapshot>>>,
}

struct MetadataDroppingThreadStore {
    snapshots: Arc<Mutex<HashMap<String, ThreadSnapshot>>>,
}

impl ThreadStoreFactory for MetadataDroppingThreadStoreFactory {
    fn id(&self) -> roder_api::thread::ThreadStoreId {
        "metadata-dropping".to_string()
    }

    fn create(&self) -> Arc<dyn ThreadStore> {
        Arc::new(MetadataDroppingThreadStore {
            snapshots: Arc::clone(&self.snapshots),
        })
    }
}

#[async_trait::async_trait]
impl ThreadStore for MetadataDroppingThreadStore {
    fn id(&self) -> roder_api::thread::ThreadStoreId {
        "metadata-dropping".to_string()
    }

    async fn create_thread(&self, metadata: ThreadMetadata) -> anyhow::Result<ThreadMetadata> {
        self.snapshots.lock().await.insert(
            metadata.thread_id.clone(),
            ThreadSnapshot {
                metadata: Some(metadata.clone()),
                events: Vec::new(),
                turns: Vec::new(),
                item_events: Vec::new(),
                extension_states: Vec::new(),
            },
        );
        Ok(metadata)
    }

    async fn list_threads(&self) -> anyhow::Result<Vec<ThreadMetadata>> {
        Ok(Vec::new())
    }

    async fn load_thread_metadata(
        &self,
        thread_id: &ThreadId,
    ) -> anyhow::Result<Option<ThreadMetadata>> {
        Ok(self
            .snapshots
            .lock()
            .await
            .get(thread_id)
            .and_then(|snapshot| snapshot.metadata.clone()))
    }

    async fn update_thread_metadata(
        &self,
        metadata: ThreadMetadata,
    ) -> anyhow::Result<ThreadMetadata> {
        let mut snapshots = self.snapshots.lock().await;
        if let Some(snapshot) = snapshots.get_mut(&metadata.thread_id) {
            snapshot.metadata = Some(metadata.clone());
        }
        Ok(metadata)
    }

    async fn load_thread(&self, thread_id: &ThreadId) -> anyhow::Result<Option<ThreadSnapshot>> {
        let snapshot = self.snapshots.lock().await.get(thread_id).cloned();
        assert!(
            tokio::task::try_id().is_some()
                || snapshot
                    .as_ref()
                    .is_none_or(|snapshot| snapshot.metadata.is_some()),
            "turn/start must not load a full snapshot to resolve the workspace fallback"
        );
        Ok(snapshot)
    }

    async fn append_event(
        &self,
        thread_id: &ThreadId,
        envelope: &EventEnvelope,
    ) -> anyhow::Result<()> {
        if let Some(snapshot) = self.snapshots.lock().await.get_mut(thread_id) {
            snapshot.events.push(envelope.clone());
        }
        Ok(())
    }
}

pub(crate) struct BlockingEchoContributor {
    pub(crate) release: Arc<Notify>,
}

impl ToolContributor for BlockingEchoContributor {
    fn id(&self) -> ToolProviderId {
        "test-blocking-echo".to_string()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        registry.register(Arc::new(BlockingEcho {
            release: Arc::clone(&self.release),
        }))
    }
}

struct BlockingEcho {
    release: Arc<Notify>,
}

#[async_trait::async_trait]
impl ToolExecutor for BlockingEcho {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "blocking_echo".to_string(),
            description: "Echo text after the test releases the tool.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "text": { "type": "string" }
                },
                "required": ["text"]
            }),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        self.release.notified().await;
        Ok(ToolResult {
            id: call.id,
            name: call.name,
            text: "from tool".to_string(),
            data: json!({ "text": "from tool" }),
            is_error: false,
        })
    }
}

pub(crate) struct TestWorkspaceRef {
    pub(crate) workspace_id: String,
    pub(crate) root_id: String,
}

pub(crate) async fn create_workspace_for_current_dir(client: &LocalAppClient) -> TestWorkspaceRef {
    let cwd = std::env::current_dir().unwrap().display().to_string();
    let result: WorkspaceCreateResult = request(
        client,
        "workspace/create",
        Some(
            serde_json::to_value(WorkspaceCreateParams {
                name: None,
                roots: vec![WorkspaceRootInput {
                    path: cwd.clone(),
                    name: None,
                }],
                default_root_path: Some(cwd),
            })
            .unwrap(),
        ),
    )
    .await;
    TestWorkspaceRef {
        workspace_id: result.workspace.id,
        root_id: result.workspace.default_root_id,
    }
}

pub(crate) async fn start_thread(
    client: &LocalAppClient,
    workspace_ref: TestWorkspaceRef,
    model: Option<&str>,
    model_provider: Option<&str>,
) -> ThreadStartResult {
    request(
        client,
        "thread/start",
        Some(
            serde_json::to_value(ThreadStartParams {
                selection: None,
                workspace_id: workspace_ref.workspace_id,
                root_id: Some(workspace_ref.root_id),
                model: model.map(str::to_string),
                model_provider: model_provider.map(str::to_string),
                reasoning: None,
                cwd: None,
                tool_allowlist: None,
                service_tier: None,
                developer_instructions: None,
                external_tools: None,
                mcp_auth_token: None,
                runner: None,
                ephemeral: false,
            })
            .unwrap(),
        ),
    )
    .await
}

pub(crate) async fn start_turn(
    client: &LocalAppClient,
    thread_id: &str,
    text: &str,
) -> TurnStartResult {
    request(
        client,
        "turn/start",
        Some(
            serde_json::to_value(TurnStartParams {
                thread_id: thread_id.to_string(),
                input: text_input(text),
                prompt: None,
                service_tier: None,
                supports_a2ui: false,
                developer_context: None,
                mcp_auth_token: None,
                model_provider: None,
                model: None,
                reasoning: None,
                policy_mode: None,
                task_ledger_required: false,
            })
            .unwrap(),
        ),
    )
    .await
}

pub(crate) async fn request<T: serde::de::DeserializeOwned>(
    client: &LocalAppClient,
    method: &str,
    params: Option<serde_json::Value>,
) -> T {
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(method)),
            method: method.to_string(),
            params,
        })
        .await;
    assert!(
        res.error.is_none(),
        "RPC error for {method}: {:?}",
        res.error
    );
    serde_json::from_value(res.result.unwrap()).unwrap()
}

pub(crate) async fn wait_for_event(events: &mut EventReceiver, thread_id: &str, kind: &str) {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if event.kind == kind && event.thread_id.as_deref() == Some(thread_id) {
            return;
        }
    }
}

pub(crate) fn text_input(text: &str) -> Vec<TurnInputItem> {
    vec![TurnInputItem {
        kind: "text".to_string(),
        text: Some(text.to_string()),
        path: None,
        image_url: None,
    }]
}
