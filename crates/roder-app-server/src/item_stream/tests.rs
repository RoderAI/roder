use super::mapping::*;
use super::*;
use roder_api::events::{
    ContextCompactionStarted, EventSource, InferenceRoutingDecisionEvent, TranscriptItemAppended,
};
use roder_api::extension::ExtensionRegistryBuilder;
use roder_api::inference::{ModelSelection, ReasoningDelta};
use roder_api::inference_routing::InferenceRoutingDecision;
use roder_api::thread::ThreadItemDelta;
use roder_api::transcript::{ContextCompactionRecord, TranscriptItem, UserMessage};
use roder_core::{RuntimeConfig, fake_provider::FakeInferenceEngine};
use std::sync::Arc;

#[tokio::test]

async fn context_compaction_started_projects_in_progress_item() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime = Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap();
    let timestamp = OffsetDateTime::UNIX_EPOCH;
    let event = EventEnvelope {
        event_id: "event-1".to_string(),
        seq: 1,
        timestamp,
        source: EventSource::Core,
        kind: "context.compaction_started".to_string(),
        thread_id: Some("thread-1".to_string()),
        turn_id: Some("turn-1".to_string()),
        event: RoderEvent::ContextCompactionStarted(ContextCompactionStarted {
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
            original_item_count: 42,
            original_estimated_tokens: 1234,
            timestamp,
        }),
    };

    let (_, _, _, events) = item_event_kinds_for_event(&runtime, &event)
        .await
        .unwrap()
        .expect("compaction start projects to item event");

    assert_eq!(events.len(), 1);
    match &events[0] {
        ThreadItemEventKind::ItemStarted {
            item:
                ThreadItem::Compaction {
                    id,
                    summary,
                    status,
                },
        } => {
            assert_eq!(id, "turn-1-compaction");
            assert_eq!(summary, "Compacting context... (42 items, ~1K tokens)");
            assert_eq!(status, &Some(ThreadItemStatus::InProgress));
        }
        other => panic!("expected in-progress compaction item, got {other:?}"),
    }
}

#[tokio::test]
async fn inference_routing_decision_projects_completed_item() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime = Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap();
    let timestamp = OffsetDateTime::UNIX_EPOCH;
    let selected = ModelSelection::roder("anthropic", "claude-sonnet-5");
    let event = EventEnvelope {
        event_id: "event-1".to_string(),
        seq: 1,
        timestamp,
        source: EventSource::Core,
        kind: "inference.routing_decision".to_string(),
        thread_id: Some("thread-1".to_string()),
        turn_id: Some("turn-1".to_string()),
        event: RoderEvent::InferenceRoutingDecision(InferenceRoutingDecisionEvent {
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
            round_index: 0,
            default_selection: ModelSelection::roder("openai", "gpt-5.5"),
            selected_selection: selected.clone(),
            decision: InferenceRoutingDecision::selected(
                "local",
                selected,
                "Large diff and failing tests",
            ),
            timestamp,
        }),
    };

    let (_, _, _, events) = item_event_kinds_for_event(&runtime, &event)
        .await
        .unwrap()
        .expect("routing decision projects to item event");

    assert_eq!(events.len(), 1);
    match &events[0] {
        ThreadItemEventKind::ItemCompleted {
            item:
                ThreadItem::RoutingDecision {
                    id,
                    decision,
                    status,
                },
        } => {
            assert_eq!(id, "turn-1-routing-decision-0");
            assert_eq!(decision.turn_id, "turn-1");
            assert_eq!(decision.selected_selection.model, "claude-sonnet-5");
            assert_eq!(status, &Some(ThreadItemStatus::Completed));
        }
        other => panic!("expected routing decision item, got {other:?}"),
    }
}

#[test]
fn context_compaction_transcript_item_completes_same_item() {
    let event = TranscriptItemAppended {
        thread_id: "thread-1".to_string(),
        turn_id: "turn-1".to_string(),
        item_type: "context_compaction".to_string(),
        item_index: Some(7),
        // A stored record carries the window it kept. Those items already
        // have their own thread items, so the projection is the summary alone.
        item: Some(TranscriptItem::ContextCompaction(ContextCompactionRecord {
            summary: "Previous transcript was compacted.".to_string(),
            retained_window: vec![TranscriptItem::UserMessage(UserMessage::text(
                "the turn's prompt",
            ))],
        })),
        timestamp: OffsetDateTime::UNIX_EPOCH,
    };
    let item = event.item.as_ref().unwrap();

    let projected = item_event_kind_from_transcript_item(&event, 7, item);

    match projected {
        ThreadItemEventKind::ItemCompleted {
            item:
                ThreadItem::Compaction {
                    id,
                    summary,
                    status,
                },
        } => {
            assert_eq!(id, "turn-1-compaction");
            assert_eq!(summary, "Previous transcript was compacted.");
            assert_eq!(status, Some(ThreadItemStatus::Completed));
        }
        other => panic!("expected completed compaction item, got {other:?}"),
    }
}

#[test]
fn reasoning_delta_starts_reasoning_item_before_delta() {
    let events = item_event_kinds_from_inference_event(
        &InferenceEvent::ReasoningDelta(ReasoningDelta {
            text: "thinking".to_string(),
        }),
        "turn-1-agent-reasoning",
        false,
    );

    assert_eq!(
        events,
        vec![
            ThreadItemEventKind::ItemStarted {
                item: ThreadItem::Reasoning {
                    id: "turn-1-agent-reasoning".to_string(),
                    summary: Vec::new(),
                    content: vec![String::new()],
                    status: Some(ThreadItemStatus::InProgress),
                },
            },
            ThreadItemEventKind::ItemDelta {
                item_id: "turn-1-agent-reasoning".to_string(),
                delta: ThreadItemDelta::ReasoningText {
                    delta: "thinking".to_string(),
                    content_index: 0,
                },
            },
        ]
    );
}

#[tokio::test]
async fn duplicate_tool_call_and_result_events_emit_once() {
    use roder_api::events::{ToolCallCompleted, ToolCallRequested};
    use roder_api::transcript::{ToolCallRecord, ToolResultRecord};

    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime = Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap();
    let timestamp = OffsetDateTime::UNIX_EPOCH;

    let req_env = EventEnvelope {
        event_id: "e1".to_string(),
        seq: 1,
        timestamp,
        source: EventSource::Core,
        kind: "tool.call_requested".to_string(),
        thread_id: Some("t1".to_string()),
        turn_id: Some("turn1".to_string()),
        event: RoderEvent::ToolCallRequested(ToolCallRequested {
            thread_id: "t1".to_string(),
            turn_id: "turn1".to_string(),
            tool_id: "call-1".to_string(),
            tool_name: "shell".to_string(),
            display_payload: None,
            timestamp,
        }),
    };
    let started1 = item_stream_notifications_for_event(&runtime, &req_env)
        .await
        .unwrap();
    assert_eq!(started1.len(), 1);

    let transcript_call_env = EventEnvelope {
        event_id: "e2".to_string(),
        seq: 2,
        timestamp,
        source: EventSource::Core,
        kind: "transcript.item_appended".to_string(),
        thread_id: Some("t1".to_string()),
        turn_id: Some("turn1".to_string()),
        event: RoderEvent::TranscriptItemAppended(TranscriptItemAppended {
            thread_id: "t1".to_string(),
            turn_id: "turn1".to_string(),
            item_type: "tool_call".to_string(),
            item_index: Some(0),
            item: Some(TranscriptItem::ToolCall(ToolCallRecord {
                id: "call-1".to_string(),
                name: "shell".to_string(),
                arguments: "{}".to_string(),
            })),
            timestamp,
        }),
    };
    let started2 = item_stream_notifications_for_event(&runtime, &transcript_call_env)
        .await
        .unwrap();
    assert!(
        started2.is_empty(),
        "duplicate ToolCall start must be suppressed"
    );

    let transcript_res_env = EventEnvelope {
        event_id: "e3".to_string(),
        seq: 3,
        timestamp,
        source: EventSource::Core,
        kind: "transcript.item_appended".to_string(),
        thread_id: Some("t1".to_string()),
        turn_id: Some("turn1".to_string()),
        event: RoderEvent::TranscriptItemAppended(TranscriptItemAppended {
            thread_id: "t1".to_string(),
            turn_id: "turn1".to_string(),
            item_type: "tool_result".to_string(),
            item_index: Some(1),
            item: Some(TranscriptItem::ToolResult(ToolResultRecord {
                id: "call-1".to_string(),
                name: Some("shell".to_string()),
                result: "ok".to_string(),
                display_payload: None,
                is_error: false,
            })),
            timestamp,
        }),
    };
    let completed1 = item_stream_notifications_for_event(&runtime, &transcript_res_env)
        .await
        .unwrap();
    assert_eq!(completed1.len(), 1);

    let completed_env = EventEnvelope {
        event_id: "e4".to_string(),
        seq: 4,
        timestamp,
        source: EventSource::Core,
        kind: "tool.call_completed".to_string(),
        thread_id: Some("t1".to_string()),
        turn_id: Some("turn1".to_string()),
        event: RoderEvent::ToolCallCompleted(ToolCallCompleted {
            thread_id: "t1".to_string(),
            turn_id: "turn1".to_string(),
            tool_id: "call-1".to_string(),
            tool_name: Some("shell".to_string()),
            display_payload: None,
            is_error: false,
            output: Some("ok".to_string()),
            timestamp,
        }),
    };
    let completed2 = item_stream_notifications_for_event(&runtime, &completed_env)
        .await
        .unwrap();
    assert!(
        completed2.is_empty(),
        "duplicate ToolCallCompleted notification must be suppressed"
    );
}

#[tokio::test]
async fn context_block_transcript_items_are_not_streamed_as_user_messages() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime = Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap();
    let appended = |item: TranscriptItem| EventEnvelope {
        event_id: "event-1".to_string(),
        seq: 1,
        timestamp: OffsetDateTime::UNIX_EPOCH,
        source: EventSource::Core,
        kind: "transcript.item_appended".to_string(),
        thread_id: Some("thread-1".to_string()),
        turn_id: Some("turn-1".to_string()),
        event: RoderEvent::TranscriptItemAppended(TranscriptItemAppended {
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
            item_type: "context_block".to_string(),
            item_index: Some(1),
            item: Some(item),
            timestamp: OffsetDateTime::UNIX_EPOCH,
        }),
    };
    let block = TranscriptItem::UserMessage(UserMessage::context_block(
        "Likely entry points: src/lib.rs",
        "entrypoints",
        roder_api::context::ContextBlockKind::EntrypointHint,
    ));
    assert!(
        item_event_kinds_for_event(&runtime, &appended(block))
            .await
            .unwrap()
            .is_none()
    );
    let prompt = TranscriptItem::UserMessage(UserMessage::text("task"));
    assert!(
        item_event_kinds_for_event(&runtime, &appended(prompt))
            .await
            .unwrap()
            .is_some()
    );
}
