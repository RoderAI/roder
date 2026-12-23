use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::StreamExt;
use roder_api::inference::{
    AgentInferenceRequest, CompletionMetadata, InferenceCapabilities, InferenceEngine,
    InferenceEvent, InferenceEventStream, InferenceProviderContext, InferenceTurnContext,
    MessageDelta, ModelDescriptor, ToolCallCompleted,
};
use roder_api::thread::ThreadStore;
use roder_api::tools::{
    ToolCall, ToolContributor, ToolExecutionContext, ToolExecutor, ToolRegistry, ToolResult,
    ToolSpec,
};
use roder_api::transcript::TranscriptItem;
use roder_app_server::LocalAppClient;
use roder_ext_jsonl_thread_store::store::JsonlThreadStore;
use roder_protocol::{ThreadReadResult, ThreadSideStartResult, TurnStartResult};
use serde_json::{Value, json};

use super::{client_with_engine, request, request_error, start_parent_thread};

/// Answers every prompt, except that "hold ..." keeps running and
/// "call <tool>" calls that tool first.
#[derive(Default)]
struct HoldingEngine(Mutex<Vec<AgentInferenceRequest>>);

fn user_texts(request: &AgentInferenceRequest) -> Vec<&str> {
    request
        .transcript
        .iter()
        .filter_map(|item| match item {
            TranscriptItem::UserMessage(message) => Some(message.text.as_str()),
            _ => None,
        })
        .collect()
}

#[async_trait::async_trait]
impl InferenceEngine for HoldingEngine {
    fn id(&self) -> String {
        roder_api::catalog::PROVIDER_MOCK.into()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(roder_api::catalog::models_for_provider(
            roder_api::catalog::PROVIDER_MOCK,
            true,
        ))
    }

    async fn stream_turn(
        &self,
        _: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let hold = user_texts(&request)
            .last()
            .is_some_and(|text| text.starts_with("hold"));
        let tool = match request.transcript.last() {
            Some(TranscriptItem::UserMessage(message)) => {
                message.text.strip_prefix("call ").map(str::to_owned)
            }
            _ => None,
        };
        self.0.lock().unwrap().push(request);
        if let Some(name) = tool {
            return Ok(futures::stream::iter([
                Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                    id: format!("call-{name}"),
                    name,
                    arguments: "{}".into(),
                })),
                Ok(InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("tool_use".into()),
                    provider_response_id: None,
                })),
            ])
            .boxed());
        }
        if hold {
            return Ok(futures::stream::pending().boxed());
        }
        Ok(futures::stream::iter([
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: "answer".into(),
                phase: None,
            })),
            Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("stop".into()),
                provider_response_id: None,
            })),
        ])
        .boxed())
    }
}

async fn send(client: &LocalAppClient, thread: &str, text: &str) -> String {
    let turn: TurnStartResult = request(
        client,
        "turn/start",
        json!({"threadId": thread, "input": [{"type": "text", "text": text}]}),
    )
    .await;
    turn.turn_id
}

async fn wait(what: &str, mut ready: impl AsyncFnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !ready().await {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

async fn idle(client: &LocalAppClient, thread: &str) {
    let runtime = &client.app_server().runtime;
    wait("an idle thread", async || {
        runtime
            .active_turn_for_thread(&thread.to_owned())
            .await
            .is_none()
    })
    .await;
}

async fn listed(client: &LocalAppClient) -> String {
    let all: Value = request(client, "thread/list", json!({})).await;
    let page: Value = request(client, "thread/list", json!({"limit": 50})).await;
    format!("{all}{page}")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_side_chat_answers_while_the_parent_is_running_and_leaves_no_trace() {
    let home = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let engine = Arc::new(HoldingEngine::default());
    let client = client_with_engine(home.path(), engine.clone(), None);
    let parent = start_parent_thread(&client, project.path()).await;
    send(&client, &parent, "first question").await;
    idle(&client, &parent).await;
    let running = send(&client, &parent, "hold the main turn").await;
    wait("the parent request", async || {
        engine.0.lock().unwrap().len() == 2
    })
    .await;
    // A full copy still needs an idle thread; a side chat does not.
    request_error(&client, "thread/branch", json!({"threadId": parent})).await;

    let mut events = client.subscribe_events();
    let side: ThreadSideStartResult =
        request(&client, "thread/side/start", json!({"threadId": parent})).await;
    let side = side.thread;
    assert_eq!(side.parent_thread_id.as_ref(), Some(&parent));
    assert_eq!(
        side.tool_allowlist,
        ["read_file", "list_files", "grep", "glob", "web_search"]
    );
    assert!(!listed(&client).await.contains(&side.id));
    while let Ok(event) = events.try_recv() {
        assert_ne!(event.thread_id.as_ref(), Some(&side.id), "{}", event.kind);
    }

    send(&client, &side.id, "what is happening?").await;
    idle(&client, &side.id).await;
    {
        let requests = engine.0.lock().unwrap();
        let asked = requests.last().unwrap();
        // The runtime adds its own context first.
        assert!(
            user_texts(asked).ends_with(&[
                "first question",
                "hold the main turn",
                "what is happening?"
            ]),
            "{:?}",
            user_texts(asked)
        );
        let developer = asked.instructions.developer.as_deref().unwrap();
        assert!(developer.contains("This is a side chat"), "{developer}");
        assert!(
            asked
                .tools
                .iter()
                .all(|tool| side.tool_allowlist.contains(&tool.name)),
            "{:?}",
            asked.tools
        );
    }
    let runtime = &client.app_server().runtime;
    assert_eq!(
        runtime.active_turn_for_thread(&parent).await,
        Some(running.clone()),
        "the side chat must not disturb the main turn"
    );

    // Ending also stops an answer that is still running.
    send(&client, &side.id, "hold the side turn").await;
    let _: Value = request(&client, "thread/side/end", json!({"threadId": side.id})).await;
    let gone: ThreadReadResult =
        request(&client, "thread/read", json!({"threadId": side.id})).await;
    assert!(gone.thread.is_none());
    let store = JsonlThreadStore {
        base_path: home.path().join("threads"),
    };
    assert!(store.load_thread(&side.id).await.unwrap().is_none());

    let _: Value = request(
        &client,
        "turn/interrupt",
        json!({"threadId": parent, "turnId": running}),
    )
    .await;
    let parent: Value = request(
        &client,
        "thread/read",
        json!({"threadId": parent, "includeTurns": true}),
    )
    .await;
    assert!(!parent.to_string().contains("what is happening?"));
}

#[tokio::test(flavor = "multi_thread")]
async fn ending_a_side_chat_cannot_delete_a_real_thread() {
    let home = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let client = client_with_engine(home.path(), Arc::new(HoldingEngine::default()), None);
    let parent = start_parent_thread(&client, project.path()).await;
    request_error(&client, "thread/side/end", json!({"threadId": parent})).await;
    assert!(listed(&client).await.contains(&parent));
}

/// `shell` never finishes and needs the workspace to itself. `read_file` does not.
struct Tools(Arc<AtomicBool>);

struct Tool(&'static str, Arc<AtomicBool>);

#[async_trait::async_trait]
impl ToolExecutor for Tool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.0.into(),
            description: String::new(),
            parameters: json!({"type": "object", "properties": {}}),
        }
    }

    async fn execute(&self, _: ToolExecutionContext, call: ToolCall) -> anyhow::Result<ToolResult> {
        if self.0 == "shell" {
            self.1.store(true, Ordering::SeqCst);
            std::future::pending::<()>().await;
        }
        Ok(ToolResult {
            id: call.id,
            name: call.name,
            text: "contents".into(),
            data: json!({}),
            is_error: false,
        })
    }
}

impl ToolContributor for Tools {
    fn id(&self) -> String {
        "side-chat-test".into()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        for name in ["shell", "read_file"] {
            registry.register(Arc::new(Tool(name, self.0.clone())))?;
        }
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_side_chat_reads_files_while_the_parent_runs_a_command() {
    let home = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let engine = Arc::new(HoldingEngine::default());
    let started = Arc::new(AtomicBool::new(false));
    let client = client_with_engine(
        home.path(),
        engine.clone(),
        Some(Arc::new(Tools(started.clone()))),
    );
    client
        .app_server()
        .runtime
        .set_policy_mode(roder_api::policy_mode::PolicyMode::Bypass, None)
        .await
        .unwrap();
    let parent = start_parent_thread(&client, project.path()).await;
    let running = send(&client, &parent, "call shell").await;
    wait("the parent command", async || {
        started.load(Ordering::SeqCst)
    })
    .await;

    let side: ThreadSideStartResult =
        request(&client, "thread/side/start", json!({"threadId": parent})).await;
    send(&client, &side.thread.id, "call read_file").await;
    idle(&client, &side.thread.id).await;
    // Not advertised, and refused if a model asks anyway.
    send(&client, &side.thread.id, "call shell").await;
    idle(&client, &side.thread.id).await;

    let _: Value = request(
        &client,
        "thread/side/end",
        json!({"threadId": side.thread.id}),
    )
    .await;
    let _: Value = request(
        &client,
        "turn/interrupt",
        json!({"threadId": parent, "turnId": running}),
    )
    .await;
}
