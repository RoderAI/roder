use super::mapping::*;
use super::*;
use roder_api::events::{EventSource, InferenceEventReceived, TranscriptItemAppended};
use roder_api::extension::ExtensionRegistryBuilder;
use roder_api::inference::{
    HostedToolCallStarted, MessageDelta, ReasoningDelta, ToolCallCompleted,
};
use roder_api::thread::ThreadItemDelta;
use roder_api::transcript::{ToolCallRecord, ToolResultRecord, TranscriptItem};
use roder_core::{RuntimeConfig, fake_provider::FakeInferenceEngine};
use serde_json::json;
use std::sync::Arc;

#[tokio::test]
async fn reasoning_delta_after_tool_event_starts_new_reasoning_item() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime = Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap();
    let thread_id = "thread-1".to_string();
    let turn_id = "turn-1".to_string();
    let timestamp = OffsetDateTime::UNIX_EPOCH;

    runtime
        .record_thread_item_event_kind(
            &thread_id,
            &turn_id,
            timestamp,
            ThreadItemEventKind::ItemDelta {
                item_id: "turn-1-agent-reasoning".to_string(),
                delta: ThreadItemDelta::ReasoningText {
                    delta: "first".to_string(),
                    content_index: 0,
                },
            },
        )
        .await
        .unwrap();
    runtime
        .record_thread_item_event_kind(
            &thread_id,
            &turn_id,
            timestamp,
            ThreadItemEventKind::ItemCompleted {
                item: ThreadItem::ToolExecution {
                    id: "tool-1".to_string(),
                    tool_call_id: "tool-1".to_string(),
                    tool_name: "read_file".to_string(),
                    status: ThreadItemStatus::Completed,
                    input: None,
                    output: Some("done".to_string()),
                    error: None,
                },
            },
        )
        .await
        .unwrap();

    let event = EventEnvelope {
        event_id: "event-1".to_string(),
        seq: 3,
        timestamp,
        source: EventSource::Core,
        kind: "inference.event_received".to_string(),
        thread_id: Some(thread_id.clone()),
        turn_id: Some(turn_id.clone()),
        event: RoderEvent::InferenceEventReceived(InferenceEventReceived {
            thread_id,
            turn_id: turn_id.clone(),
            event: InferenceEvent::ReasoningDelta(ReasoningDelta {
                text: "second".to_string(),
            }),
            timestamp,
        }),
    };

    let (_, _, _, events) = item_event_kinds_for_event(&runtime, &event)
        .await
        .unwrap()
        .expect("reasoning event projects to item events");

    assert_eq!(
        events,
        vec![
            ThreadItemEventKind::ItemStarted {
                item: ThreadItem::Reasoning {
                    id: "turn-1-agent-reasoning-2".to_string(),
                    summary: Vec::new(),
                    content: vec![String::new()],
                    status: Some(ThreadItemStatus::InProgress),
                },
            },
            ThreadItemEventKind::ItemDelta {
                item_id: "turn-1-agent-reasoning-2".to_string(),
                delta: ThreadItemDelta::ReasoningText {
                    delta: "second".to_string(),
                    content_index: 0,
                },
            },
        ]
    );
}

#[tokio::test]
async fn message_delta_after_completed_message_starts_a_new_item() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime = Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap();
    let thread_id = "thread-1".to_string();
    let turn_id = "turn-1".to_string();
    let timestamp = OffsetDateTime::UNIX_EPOCH;
    let message_event = |text: &str| EventEnvelope {
        event_id: format!("event-{text}"),
        seq: 1,
        timestamp,
        source: EventSource::Core,
        kind: "inference.event_received".to_string(),
        thread_id: Some(thread_id.clone()),
        turn_id: Some(turn_id.clone()),
        event: RoderEvent::InferenceEventReceived(InferenceEventReceived {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            event: InferenceEvent::MessageDelta(MessageDelta {
                text: text.to_string(),
                phase: None,
            }),
            timestamp,
        }),
    };
    let started = |events: &[ThreadItemEventKind]| {
        events
            .iter()
            .any(|event| matches!(event, ThreadItemEventKind::ItemStarted { .. }))
    };
    let record = |events: Vec<ThreadItemEventKind>| {
        let runtime = &runtime;
        let thread_id = &thread_id;
        let turn_id = &turn_id;
        async move {
            for kind in events {
                runtime
                    .record_thread_item_event_kind(thread_id, turn_id, timestamp, kind)
                    .await
                    .unwrap();
            }
        }
    };

    let (_, _, _, first) = item_event_kinds_for_event(&runtime, &message_event("Checking."))
        .await
        .unwrap()
        .unwrap();
    assert!(started(&first));
    record(first).await;

    // Still streaming: deltas append to the open item.
    let (_, _, _, more) = item_event_kinds_for_event(&runtime, &message_event(" More."))
        .await
        .unwrap()
        .unwrap();
    assert!(!started(&more));
    record(more).await;

    record(vec![ThreadItemEventKind::ItemCompleted {
        item: ThreadItem::AgentMessage {
            id: "turn-1-agent-final_answer".to_string(),
            text: "Checking. More.".to_string(),
            phase: Some("final_answer".to_string()),
            status: Some(ThreadItemStatus::Completed),
        },
    }])
    .await;

    let (_, _, _, next) = item_event_kinds_for_event(&runtime, &message_event("Done."))
        .await
        .unwrap()
        .unwrap();
    assert!(
        started(&next),
        "text after a completed message must open a new item: {next:?}"
    );
}

#[test]
fn message_delta_starts_agent_item_before_delta() {
    let events = item_event_kinds_from_inference_event(
        &InferenceEvent::MessageDelta(MessageDelta {
            text: "hello".to_string(),
            phase: Some("final_answer".to_string()),
        }),
        "turn-1-agent-final_answer",
        false,
    );

    assert_eq!(
        events,
        vec![
            ThreadItemEventKind::ItemStarted {
                item: ThreadItem::AgentMessage {
                    id: "turn-1-agent-final_answer".to_string(),
                    text: String::new(),
                    phase: Some("final_answer".to_string()),
                    status: Some(ThreadItemStatus::InProgress),
                },
            },
            ThreadItemEventKind::ItemDelta {
                item_id: "turn-1-agent-final_answer".to_string(),
                delta: ThreadItemDelta::AgentMessageText {
                    delta: "hello".to_string(),
                    phase: Some("final_answer".to_string()),
                },
            },
        ]
    );
}

#[test]
fn provider_tool_events_are_not_public_item_events() {
    let events = item_event_kinds_from_inference_event(
        &InferenceEvent::ToolCallCompleted(ToolCallCompleted {
            id: "tool-1".to_string(),
            name: "shell".to_string(),
            arguments: "{}".to_string(),
        }),
        "tool-1",
        false,
    );

    assert!(events.is_empty());
}

#[test]
fn hosted_tool_start_can_be_public_item_event() {
    let events = item_event_kinds_from_inference_event(
        &InferenceEvent::HostedToolCallStarted(HostedToolCallStarted {
            id: "search-1".to_string(),
            name: "web_search".to_string(),
        }),
        "search-1",
        false,
    );

    assert_eq!(
        events,
        vec![ThreadItemEventKind::ItemStarted {
            item: ThreadItem::ToolExecution {
                id: "search-1".to_string(),
                tool_call_id: "search-1".to_string(),
                tool_name: "web_search".to_string(),
                status: ThreadItemStatus::InProgress,
                input: None,
                output: None,
                error: None,
            },
        }]
    );
}

#[test]
fn hosted_tool_results_are_kept_on_the_item() {
    use roder_api::inference::{HostedToolCallUpdated, HostedToolResult};
    let update = |result| {
        item_event_kinds_from_inference_event(
            &InferenceEvent::HostedToolCallUpdated(HostedToolCallUpdated {
                id: "mcp-1".to_string(),
                name: "mcp__docs__find".to_string(),
                arguments: r#"{"q":"x"}"#.to_string(),
                result,
            }),
            "mcp-1",
            true,
        )
    };
    assert!(update(None).is_empty());
    let result = |is_error| {
        Some(HostedToolResult {
            output: "text".to_string(),
            is_error,
        })
    };
    for (is_error, expected) in [
        (false, (ThreadItemStatus::Completed, Some("text"), None)),
        (true, (ThreadItemStatus::Failed, None, Some("text"))),
    ] {
        let events = update(result(is_error));
        let [
            ThreadItemEventKind::ItemCompleted {
                item:
                    ThreadItem::ToolExecution {
                        status,
                        input,
                        output,
                        error,
                        ..
                    },
            },
        ] = events.as_slice()
        else {
            panic!("expected one completed tool, got {events:?}");
        };
        assert_eq!((*status, output.as_deref(), error.as_deref()), expected);
        assert_eq!(input, &Some(json!({"q": "x"})));
    }
}

#[test]
fn transcript_tool_start_and_result_share_tool_execution_id() {
    let timestamp = OffsetDateTime::UNIX_EPOCH;
    let start = TranscriptItem::ToolCall(ToolCallRecord {
        id: "tool-1".to_string(),
        name: "shell".to_string(),
        arguments: "{\"cmd\":\"pwd\"}".to_string(),
    });
    let result = TranscriptItem::ToolResult(ToolResultRecord {
        id: "tool-1".to_string(),
        name: Some("shell".to_string()),
        result: "/tmp".to_string(),
        display_payload: Some(json!({ "cmd": "pwd" })),
        is_error: false,
    });
    let appended = TranscriptItemAppended {
        thread_id: "thread-1".to_string(),
        turn_id: "turn-1".to_string(),
        item_type: "tool_call".to_string(),
        item_index: Some(1),
        item: Some(start.clone()),
        timestamp,
    };
    let completed = TranscriptItemAppended {
        item_type: "tool_result".to_string(),
        item: Some(result.clone()),
        ..appended.clone()
    };

    assert_eq!(
        item_event_kind_from_transcript_item(&appended, 1, &start),
        ThreadItemEventKind::ItemStarted {
            item: ThreadItem::ToolExecution {
                id: "tool-1".to_string(),
                tool_call_id: "tool-1".to_string(),
                tool_name: "shell".to_string(),
                status: ThreadItemStatus::InProgress,
                input: Some(json!({ "cmd": "pwd" })),
                output: None,
                error: None,
            },
        }
    );
    assert_eq!(
        item_event_kind_from_transcript_item(&completed, 2, &result),
        ThreadItemEventKind::ItemCompleted {
            item: ThreadItem::ToolExecution {
                id: "tool-1".to_string(),
                tool_call_id: "tool-1".to_string(),
                tool_name: "shell".to_string(),
                status: ThreadItemStatus::Completed,
                input: Some(json!({ "cmd": "pwd" })),
                output: Some("/tmp".to_string()),
                error: None,
            },
        }
    );
}
