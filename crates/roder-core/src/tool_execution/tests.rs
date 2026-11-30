use super::is_subagent_task_tool;

#[test]
fn subagent_task_tool_detection_excludes_task_ledger_namespace() {
    assert!(is_subagent_task_tool("task"));
    assert!(is_subagent_task_tool("task_explore"));
    assert!(!is_subagent_task_tool("task_ledger.update"));
}

#[tokio::test]
async fn test_runtime_turn_tool_executor_persists_tool_call() {
    use super::RuntimeTurnToolExecutor;
    use roder_api::extension::ExtensionRegistryBuilder;
    use roder_api::inference::{
        InferenceCapabilities, InferenceEngine, InferenceEventStream, InferenceProviderContext,
        InferenceTurnContext, ModelDescriptor, ToolCallCompleted, TurnToolExecutor,
    };
    use roder_api::transcript::TranscriptItem;
    use std::sync::Arc;

    struct MockInferenceEngine;

    #[async_trait::async_trait]
    impl InferenceEngine for MockInferenceEngine {
        fn id(&self) -> roder_api::extension::InferenceEngineId {
            "mock".to_string()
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
            _request: roder_api::inference::AgentInferenceRequest,
        ) -> anyhow::Result<InferenceEventStream> {
            Ok(Box::pin(futures::stream::empty()))
        }
    }

    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(MockInferenceEngine));
    let runtime = Arc::new(
        crate::runtime::Runtime::new(
            builder.build().unwrap(),
            crate::runtime::RuntimeConfig::default(),
        )
        .unwrap(),
    );
    let thread = runtime.create_thread(None).await.unwrap();
    let executor = RuntimeTurnToolExecutor {
        runtime: Arc::clone(&runtime),
        thread_id: thread.thread_id,
        turn_id: "test_turn_1".to_string(),
        workspace: None,
        deadline: None,
    };
    let mut events = runtime.subscribe_events();
    let _ = executor
        .execute(ToolCallCompleted {
            id: "call_1".to_string(),
            name: "test_tool".to_string(),
            arguments: "{}".to_string(),
        })
        .await;

    let mut found_tool_call = false;
    while let Ok(envelope) = events.try_recv() {
        if let roder_api::events::RoderEvent::TranscriptItemAppended(appended) = envelope.event
            && let Some(TranscriptItem::ToolCall(tc)) = appended.item
            && tc.id == "call_1"
            && tc.name == "test_tool"
        {
            found_tool_call = true;
            break;
        }
    }
    assert!(
        found_tool_call,
        "The ToolCall record must be persisted and broadcast when execute() is called on RuntimeTurnToolExecutor"
    );
}
