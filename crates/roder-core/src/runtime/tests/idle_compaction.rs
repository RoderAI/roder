use super::*;
use std::time::Duration;

#[derive(Default)]
struct CacheEngine(StdMutex<Vec<AgentInferenceRequest>>);

#[async_trait::async_trait]
impl InferenceEngine for CacheEngine {
    fn id(&self) -> String {
        "anthropic".into()
    }
    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }
    fn prompt_cache_lifetime(&self, _: &AgentInferenceRequest) -> Option<Duration> {
        Some(Duration::from_secs(300))
    }
    async fn list_models(
        &self,
        _: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(roder_api::catalog::models_for_provider("anthropic", false))
    }
    async fn stream_turn(
        &self,
        _: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        self.0.lock().unwrap().push(request);
        Ok(Box::pin(stream::iter([
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: "Keep the goal.".into(),
                phase: None,
            })),
            Ok(InferenceEvent::Usage(TokenUsage::new(400_000, 10, 400_010))),
            Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("stop".into()),
                provider_response_id: None,
            })),
        ])))
    }
}

#[tokio::test]
async fn resumed_turn_replaces_timer_and_idle_summary_preserves_request_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(CacheEngine::default());
    let mut registry = ExtensionRegistryBuilder::new();
    registry.inference_engine(engine.clone());
    registry.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: dir.path().join("threads"),
    }));
    let runtime = Arc::new(
        Runtime::new(
            registry.build().unwrap(),
            RuntimeConfig {
                default_provider: "anthropic".into(),
                default_model: "claude-sonnet-4-6".into(),
                file_backed_dynamic_context: false,
                ..Default::default()
            },
        )
        .unwrap(),
    );
    let thread_id = runtime.create_thread(None).await.unwrap().thread_id;
    let mut events = runtime.subscribe_events();
    let req = StartTurnRequest {
        thread_id: thread_id.clone(),
        workspace: test_workspace(),
        message: "Remember the goal. ".repeat(100),
        instructions: crate::default_instructions(),
        images: vec![],
        provider_override: None,
        model_override: None,
        reasoning_override: None,
        developer_context: None,
        task_ledger_required: false,
        service_tier_override: None,
    };
    // Advance only between turns: file-store I/O runs on real worker threads.
    for _ in 0..2 {
        let turn = runtime.start_turn(req.clone()).await.unwrap();
        loop {
            let event = tokio::time::timeout(Duration::from_secs(5), events.recv())
                .await
                .unwrap()
                .unwrap();
            match event.event {
                RoderEvent::TurnCompleted(done) if done.turn_id == turn => break,
                RoderEvent::TurnFailed(failure) => panic!("{}", failure.error),
                _ => {}
            }
        }
        runtime.wait_for_finishing_turns(&thread_id).await;
        assert!(
            runtime
                .idle_compactions
                .lock()
                .await
                .contains_key(&thread_id)
        );
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(160)).await;
        tokio::task::yield_now().await;
        tokio::time::resume();
    }
    assert_eq!(engine.0.lock().unwrap().len(), 2);
    tokio::time::pause();
    // The second turn has been idle for 160 seconds. Its five-minute
    // cache should trigger compaction at the four-minute mark.
    tokio::time::advance(Duration::from_secs(81)).await;
    tokio::time::resume();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if matches!(
                events.recv().await.unwrap().event,
                RoderEvent::ContextCompactionRecorded(_)
            ) {
                break;
            }
        }
    })
    .await
    .unwrap();
    let snapshot = runtime.load_thread(&thread_id).await.unwrap().unwrap();
    assert!(
        snapshot
            .turns
            .last()
            .unwrap()
            .items
            .iter()
            .any(crate::compaction::is_compaction_boundary)
    );
    let requests = engine.0.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[1].tools, requests[2].tools);
    assert_eq!(requests[1].instructions, requests[2].instructions);
    assert!(requests[2].transcript.starts_with(&requests[1].transcript));
}
