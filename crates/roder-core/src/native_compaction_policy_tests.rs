use std::sync::{Arc, Mutex};

use futures::stream;
use roder_api::{
    extension::ExtensionRegistryBuilder,
    inference::*,
    provider_error::{ProviderFailure, ProviderFailureKind},
    transcript::{ToolCallRecord, ToolResultRecord, TranscriptItem, UserMessage},
};
use serde_json::json;

use crate::{Runtime, RuntimeConfig, compaction::CompactionOptions};

#[derive(Clone, Copy)]
enum Outcome {
    Complete,
    Unsupported,
    TooLarge,
    RecoverOnRetry,
}

struct Engine {
    outcome: Outcome,
    requests: Mutex<Vec<AgentInferenceRequest>>,
}

#[async_trait::async_trait]
impl InferenceEngine for Engine {
    fn id(&self) -> String {
        "openai".into()
    }
    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::text_only()
    }
    fn requires_native_compaction(&self) -> bool {
        true
    }
    async fn list_models(
        &self,
        _: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(vec![])
    }
    async fn stream_turn(
        &self,
        _: InferenceTurnContext<'_>,
        _: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        panic!("OpenAI must never use Roder summary inference")
    }
    async fn compact_turn(
        &self,
        _: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<Option<InferenceEventStream>> {
        let attempts = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(request);
            requests.len()
        };
        let overflow = || {
            ProviderFailure::new(
                ProviderFailureKind::ContextWindowExceeded,
                "native context too large",
            )
            .into()
        };
        match self.outcome {
            Outcome::Unsupported => Ok(None),
            Outcome::TooLarge => Err(overflow()),
            Outcome::RecoverOnRetry if attempts == 1 => {
                Ok(Some(Box::pin(stream::iter([Err(overflow())]))))
            }
            Outcome::Complete | Outcome::RecoverOnRetry => Ok(Some(Box::pin(stream::iter(vec![
                Ok(InferenceEvent::ProviderMetadata(json!({
                    "output": [{"type":"compaction","encrypted_content":"opaque"}],
                    "compacted_input": [{"type":"compaction","encrypted_content":"opaque"}]
                }))),
                Ok(InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("completed".into()),
                    provider_response_id: None,
                })),
            ])))),
        }
    }
}

#[tokio::test]
async fn native_overflow_retries_once_with_less_tool_text_and_no_local_summary() {
    let user = TranscriptItem::UserMessage(UserMessage::text("keep the active request"));
    let call = TranscriptItem::ToolCall(ToolCallRecord {
        id: "read-1".into(),
        name: "read_file".into(),
        arguments: "{}".into(),
    });
    let result = TranscriptItem::ToolResult(ToolResultRecord {
        id: "read-1".into(),
        name: Some("read_file".into()),
        result: "evidence: 界".repeat(8_000),
        display_payload: Some(json!({"test_payload": true})),
        is_error: false,
    });
    let history = vec![user, call, result];
    for outcome in [Outcome::RecoverOnRetry, Outcome::TooLarge] {
        let (runtime, engine) = runtime(outcome);
        runtime
            .config
            .write()
            .await
            .reliability
            .provider_retry_max_attempts = 1;
        let result = runtime
            .compact_transcript_if_needed(
                &"thread".into(),
                &"turn".into(),
                "openai",
                "gpt-6.2-sol",
                history.clone(),
                CompactionOptions::default(),
            )
            .await;
        let requests = engine.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].transcript, history);
        assert_eq!(&requests[1].transcript[..2], &history[..2]);
        let TranscriptItem::ToolResult(reduced) = &requests[1].transcript[2] else {
            panic!("expected the original call's tool result");
        };
        assert_eq!(reduced.id, "read-1");
        assert_eq!(reduced.display_payload, Some(json!({"test_payload": true})));
        assert!(reduced.result.len() <= 16_000);
        assert!(reduced.result.starts_with("evidence: 界"));
        assert!(reduced.result.contains("tool output pruned from context"));
        if matches!(outcome, Outcome::RecoverOnRetry) {
            assert!(matches!(
                result.unwrap().as_slice(),
                [TranscriptItem::ProviderMetadata(_)]
            ));
            assert_eq!(runtime.compaction_generation(&"thread".into()), 1);
        } else {
            assert!(crate::compaction::is_context_overflow_failure(
                &result.unwrap_err()
            ));
            assert_eq!(runtime.compaction_generation(&"thread".into()), 0);
        }
    }
}

#[tokio::test]
async fn native_compaction_can_repeat_in_a_long_turn_after_the_window_fills_again() {
    let (runtime, engine) = runtime(Outcome::Complete);
    let thread = "thread".into();
    let turn = "turn".into();
    let mut history = vec![TranscriptItem::UserMessage(UserMessage::text(
        "initial context ".repeat(500),
    ))];
    for pass in 0..3 {
        history = runtime
            .compact_transcript_if_needed(
                &thread,
                &turn,
                "openai",
                "gpt-6.2-sol",
                history,
                runtime.compaction_options_for_turn(&thread, pass == 0),
            )
            .await
            .unwrap();
        assert_eq!(
            runtime.compaction_generation(&thread),
            if pass == 2 { 2 } else { 1 }
        );
        if pass == 1 {
            history.push(TranscriptItem::ToolResult(ToolResultRecord {
                id: "more-evidence".into(),
                name: Some("read".into()),
                result: "new context ".repeat(2_000),
                display_payload: None,
                is_error: false,
            }));
        }
    }
    assert_eq!(engine.requests.lock().unwrap().len(), 2);
}

fn runtime(outcome: Outcome) -> (Runtime, Arc<Engine>) {
    let engine = Arc::new(Engine {
        outcome,
        requests: Mutex::new(vec![]),
    });
    let mut registry = ExtensionRegistryBuilder::new();
    registry.inference_engine(engine.clone());
    let config = RuntimeConfig {
        default_provider: "openai".into(),
        auto_compact_token_limit: Some(1_000),
        ..RuntimeConfig::default()
    };
    (
        Runtime::new(registry.build().unwrap(), config).unwrap(),
        engine,
    )
}

#[tokio::test]
async fn live_context_window_override_changes_native_compaction_watermark() {
    let (runtime, engine) = runtime(Outcome::Complete);
    runtime.config.write().await.auto_compact_token_limit = None;
    let transcript = vec![TranscriptItem::UserMessage(UserMessage::text(
        "evidence ".repeat(1_000),
    ))];
    let untouched = runtime
        .compact_transcript_if_needed(
            &"thread".into(),
            &"first".into(),
            "openai",
            "gpt-6.2-sol",
            transcript.clone(),
            CompactionOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(untouched, transcript);
    assert!(engine.requests.lock().unwrap().is_empty());
    runtime.set_model_context_window(Some(1_000)).await.unwrap();
    let compacted = runtime
        .compact_transcript_if_needed(
            &"thread".into(),
            &"second".into(),
            "openai",
            "gpt-6.2-sol",
            transcript,
            CompactionOptions::default(),
        )
        .await
        .unwrap();
    assert!(matches!(
        compacted.as_slice(),
        [TranscriptItem::ProviderMetadata(_)]
    ));
    assert_eq!(engine.requests.lock().unwrap().len(), 1);
    runtime.set_model_context_window(None).await.unwrap();
    let transcript = vec![TranscriptItem::UserMessage(UserMessage::text(
        "evidence ".repeat(1_000),
    ))];
    let untouched = runtime
        .compact_transcript_if_needed(
            &"other-thread".into(),
            &"third".into(),
            "openai",
            "gpt-6.2-sol",
            transcript.clone(),
            CompactionOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(untouched, transcript);
    assert_eq!(engine.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn openai_compacts_at_watermark_and_preserves_old_tool_outputs() {
    let (runtime, engine) = runtime(Outcome::Complete);
    let transcript = vec![
        TranscriptItem::UserMessage(UserMessage::text("goal")),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "old".into(),
            name: Some("read".into()),
            result: "evidence".repeat(6_000),
            display_payload: None,
            is_error: false,
        }),
        TranscriptItem::UserMessage(UserMessage::text("continue")),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "new".into(),
            name: Some("read".into()),
            result: "recent".into(),
            display_payload: None,
            is_error: false,
        }),
    ];
    let compacted = runtime
        .compact_transcript_if_needed(
            &"thread".into(),
            &"turn".into(),
            "openai",
            "gpt-5.5",
            transcript.clone(),
            CompactionOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(compacted.len(), 1);
    assert!(
        matches!(&compacted[0], TranscriptItem::ProviderMetadata(value)
        if value["compacted_input"][0]["encrypted_content"] == "opaque")
    );
    let requests = engine.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].transcript, transcript);
}

#[tokio::test]
async fn openai_native_failures_never_fall_back_to_local_summaries() {
    for outcome in [Outcome::Unsupported, Outcome::TooLarge] {
        let (runtime, engine) = runtime(outcome);
        let error = runtime
            .compact_transcript_if_needed(
                &"thread".into(),
                &"turn".into(),
                "openai",
                "uncatalogued-openai-model",
                vec![TranscriptItem::UserMessage(UserMessage::text(
                    "history".repeat(1_000),
                ))],
                CompactionOptions {
                    force: true,
                    ..CompactionOptions::default()
                },
            )
            .await
            .unwrap_err();
        match outcome {
            Outcome::TooLarge => assert_eq!(
                error.downcast_ref::<ProviderFailure>().unwrap().kind,
                ProviderFailureKind::ContextWindowExceeded
            ),
            Outcome::Unsupported => {
                assert!(error.to_string().contains("requires native compaction"))
            }
            Outcome::Complete | Outcome::RecoverOnRetry => unreachable!(),
        }
        assert_eq!(engine.requests.lock().unwrap().len(), 1);
        assert_eq!(runtime.compaction_generation(&"thread".into()), 0);
    }
}

#[tokio::test]
async fn context_assembly_defers_compaction_until_provider_selection() {
    let engine = Arc::new(Engine {
        outcome: Outcome::Complete,
        requests: Mutex::new(vec![]),
    });
    let mut registry = ExtensionRegistryBuilder::new();
    registry.inference_engine(engine.clone());
    registry.inference_engine(Arc::new(crate::fake_provider::FakeInferenceEngine));
    let runtime = Runtime::new(
        registry.build().unwrap(),
        RuntimeConfig {
            auto_compact_token_limit: Some(1_000),
            ..RuntimeConfig::default()
        },
    )
    .unwrap();
    let request = crate::StartTurnRequest {
        thread_id: "thread".into(),
        message: "user goal".repeat(1_000),
        images: vec![],
        provider_override: None,
        model_override: None,
        reasoning_override: None,
        workspace: std::env::current_dir().unwrap().display().to_string(),
        instructions: InstructionBundle::default(),
        developer_context: None,
        task_ledger_required: false,
        service_tier_override: None,
    };
    assert_ne!(runtime.status().await.default_provider, "openai");
    let transcript = runtime
        .transcript_for_turn(&request, &"turn".into())
        .await
        .unwrap()
        .items;
    assert!(engine.requests.lock().unwrap().is_empty());
    let transcript = runtime
        .compact_transcript_if_needed(
            &request.thread_id,
            &"turn".into(),
            "openai",
            "gpt-5.5",
            transcript,
            CompactionOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(transcript.len(), 1);
    assert!(
        matches!(&transcript[0], TranscriptItem::ProviderMetadata(value)
        if value["compacted_input"][0]["encrypted_content"] == "opaque")
    );
    assert_eq!(engine.requests.lock().unwrap().len(), 1);
}

struct RouteToMock;

#[async_trait::async_trait]
impl roder_api::inference_routing::InferenceRouter for RouteToMock {
    fn id(&self) -> String {
        "test-router".into()
    }
    async fn route(
        &self,
        _: roder_api::inference_routing::InferenceRoutingContext,
    ) -> anyhow::Result<roder_api::inference_routing::InferenceRoutingDecision> {
        Ok(
            roder_api::inference_routing::InferenceRoutingDecision::selected(
                "test-router",
                ModelSelection::roder("mock", "mock"),
                "use mock",
            ),
        )
    }
}

#[tokio::test]
async fn routing_avoids_failing_native_compaction_on_default_provider() {
    use roder_api::{events::RoderEvent, inference_routing::ModelSelectionMode};
    let engine = Arc::new(Engine {
        outcome: Outcome::TooLarge,
        requests: Mutex::new(vec![]),
    });
    let mut registry = ExtensionRegistryBuilder::new();
    registry.inference_engine(engine.clone());
    registry.inference_engine(Arc::new(crate::fake_provider::FakeInferenceEngine));
    registry.inference_router(Arc::new(RouteToMock));
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().to_path_buf();
    registry.thread_store_factory(Arc::new(
        roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory {
            base_path: root.clone(),
        },
    ));
    let runtime = Arc::new(
        Runtime::new(
            registry.build().unwrap(),
            RuntimeConfig {
                default_provider: "openai".into(),
                default_model: "gpt-5.5".into(),
                auto_compact_token_limit: Some(1_000),
                ..Default::default()
            },
        )
        .unwrap(),
    );
    let workspace = root.display().to_string();
    let thread = runtime
        .create_thread_with(crate::CreateThreadRequest {
            title: None,
            workspace: workspace.clone(),
            workspace_id: None,
            root_id: None,
            provider: Some("openai".into()),
            model: Some("gpt-5.5".into()),
            tool_allowlist: vec![],
            service_tier: None,
            developer_instructions: None,
            external_tools: vec![],
            selection_mode: Some(ModelSelectionMode::auto(
                "auto",
                "test-router",
                "Auto",
                ModelSelection::roder("openai", "gpt-5.5"),
                None,
                None,
            )),
            runner: None,
        })
        .await
        .unwrap()
        .thread_id;
    let mut events = runtime.subscribe_events();
    let turn = runtime
        .start_turn(crate::StartTurnRequest {
            thread_id: thread,
            message: "history ".repeat(1_000),
            images: vec![],
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace,
            instructions: Default::default(),
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();
    let mut compacted_estimate = None;
    let mut assembled_estimate = None;
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let envelope = events.recv().await.unwrap();
            if envelope.turn_id.as_deref() != Some(&turn) {
                continue;
            }
            match envelope.event {
                RoderEvent::ContextCompactionRecorded(event) => {
                    compacted_estimate = Some(event.compacted_estimated_tokens);
                }
                RoderEvent::ContextAssemblyCompleted(event) => {
                    assert!(compacted_estimate.is_some());
                    assembled_estimate = Some(event.prompt_estimated_tokens);
                }
                RoderEvent::TurnCompleted(_) => break,
                RoderEvent::TurnFailed(event) => panic!("turn failed: {}", event.error),
                _ => {}
            }
        }
    })
    .await
    .expect("routed turn did not complete");
    assert!(engine.requests.lock().unwrap().is_empty());
    assert!(assembled_estimate.is_some());
    assert_eq!(assembled_estimate, compacted_estimate);
}
