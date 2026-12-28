use roder_api::events::{TranscriptItemAppended, TurnId};
use roder_api::inference::InferenceEvent;
use roder_api::thread::{ThreadItem, ThreadItemDelta, ThreadItemEventKind, ThreadItemStatus};
use roder_api::transcript::TranscriptItem;

use super::{agent_message_item_id, compaction_item_id, streamed_user_item_id};

pub(super) fn item_id_for_inference_event(turn_id: &str, event: &InferenceEvent) -> Option<String> {
    match event {
        InferenceEvent::MessageDelta(delta) => {
            Some(agent_message_item_id(turn_id, delta.phase.as_deref()))
        }
        InferenceEvent::ReasoningDelta(_) => {
            Some(agent_message_item_id(turn_id, Some("reasoning")))
        }
        InferenceEvent::HostedToolCallStarted(call) => Some(call.id.clone()),
        InferenceEvent::HostedToolCallCompleted(call) => Some(call.id.clone()),
        InferenceEvent::HostedToolCallUpdated(call) => Some(call.id.clone()),
        _ => None,
    }
}

pub(super) fn item_event_kinds_from_inference_event(
    event: &InferenceEvent,
    item_id: &str,
    item_exists: bool,
) -> Vec<ThreadItemEventKind> {
    match event {
        InferenceEvent::MessageDelta(delta) => {
            let mut events = Vec::new();
            if !item_exists {
                events.push(ThreadItemEventKind::ItemStarted {
                    item: ThreadItem::AgentMessage {
                        id: item_id.to_string(),
                        text: String::new(),
                        phase: delta.phase.clone(),
                        status: Some(ThreadItemStatus::InProgress),
                    },
                });
            }
            events.push(ThreadItemEventKind::ItemDelta {
                item_id: item_id.to_string(),
                delta: ThreadItemDelta::AgentMessageText {
                    delta: delta.text.clone(),
                    phase: delta.phase.clone(),
                },
            });
            events
        }
        InferenceEvent::ReasoningDelta(delta) => {
            let mut events = Vec::new();
            if !item_exists {
                events.push(ThreadItemEventKind::ItemStarted {
                    item: ThreadItem::Reasoning {
                        id: item_id.to_string(),
                        summary: Vec::new(),
                        content: vec![String::new()],
                        status: Some(ThreadItemStatus::InProgress),
                    },
                });
            }
            events.push(ThreadItemEventKind::ItemDelta {
                item_id: item_id.to_string(),
                delta: ThreadItemDelta::ReasoningText {
                    delta: delta.text.clone(),
                    content_index: 0,
                },
            });
            events
        }
        InferenceEvent::HostedToolCallStarted(call) => {
            if item_exists {
                return Vec::new();
            }
            vec![ThreadItemEventKind::ItemStarted {
                item: ThreadItem::ToolExecution {
                    id: call.id.clone(),
                    tool_call_id: call.id.clone(),
                    tool_name: call.name.clone(),
                    status: ThreadItemStatus::InProgress,
                    input: None,
                    output: None,
                    error: None,
                },
            }]
        }
        InferenceEvent::HostedToolCallCompleted(call) => {
            vec![ThreadItemEventKind::ItemCompleted {
                item: ThreadItem::ToolExecution {
                    id: call.id.clone(),
                    tool_call_id: call.id.clone(),
                    tool_name: call.name.clone(),
                    status: ThreadItemStatus::Completed,
                    input: serde_json::from_str(&call.arguments).ok(),
                    output: None,
                    error: None,
                },
            }]
        }
        InferenceEvent::HostedToolCallUpdated(call) => {
            // The item already exists while the tool runs. Its input is
            // recorded together with the result.
            let Some(result) = &call.result else {
                return Vec::new();
            };
            let output = Some(result.output.clone());
            let (status, output, error) = if result.is_error {
                (ThreadItemStatus::Failed, None, output)
            } else {
                (ThreadItemStatus::Completed, output, None)
            };
            vec![ThreadItemEventKind::ItemCompleted {
                item: ThreadItem::ToolExecution {
                    id: call.id.clone(),
                    tool_call_id: call.id.clone(),
                    tool_name: call.name.clone(),
                    status,
                    input: serde_json::from_str(&call.arguments).ok(),
                    output,
                    error,
                },
            }]
        }
        _ => Vec::new(),
    }
}

pub(super) fn item_event_kind_from_transcript_item(
    event: &TranscriptItemAppended,
    index: usize,
    item: &TranscriptItem,
) -> ThreadItemEventKind {
    let item = thread_item_from_transcript_item(&event.turn_id, index, item);
    match item {
        ThreadItem::ToolExecution {
            status: ThreadItemStatus::InProgress,
            ..
        } => ThreadItemEventKind::ItemStarted { item },
        _ => ThreadItemEventKind::ItemCompleted { item },
    }
}

fn thread_item_from_transcript_item(
    turn_id: &TurnId,
    index: usize,
    item: &TranscriptItem,
) -> ThreadItem {
    match item {
        TranscriptItem::UserMessage(message) => ThreadItem::UserMessage {
            id: streamed_user_item_id(turn_id, index),
            text: message.text.clone(),
            images: message.images.clone(),
            status: Some(ThreadItemStatus::Completed),
        },
        TranscriptItem::AssistantMessage(message) => ThreadItem::AgentMessage {
            id: agent_message_item_id(turn_id, message.phase.as_deref()),
            text: message.text.clone(),
            phase: message.phase.clone(),
            status: Some(ThreadItemStatus::Completed),
        },
        TranscriptItem::ReasoningSummary(summary) => ThreadItem::Reasoning {
            id: agent_message_item_id(turn_id, Some("reasoning")),
            summary: Vec::new(),
            content: vec![summary.text.clone()],
            status: Some(ThreadItemStatus::Completed),
        },
        TranscriptItem::ToolCall(call) => ThreadItem::ToolExecution {
            id: call.id.clone(),
            tool_call_id: call.id.clone(),
            tool_name: call.name.clone(),
            status: ThreadItemStatus::InProgress,
            input: serde_json::from_str(&call.arguments).ok(),
            output: None,
            error: None,
        },
        TranscriptItem::ToolResult(result) => ThreadItem::ToolExecution {
            id: result.id.clone(),
            tool_call_id: result.id.clone(),
            tool_name: result.name.clone().unwrap_or_else(|| "tool".to_string()),
            status: if result.is_error {
                ThreadItemStatus::Failed
            } else {
                ThreadItemStatus::Completed
            },
            input: result.display_payload.clone(),
            output: (!result.is_error).then(|| result.result.clone()),
            error: result.is_error.then(|| result.result.clone()),
        },
        TranscriptItem::ContextCompaction(compaction) => ThreadItem::Compaction {
            id: compaction_item_id(turn_id),
            summary: compaction.summary.clone(),
            status: Some(ThreadItemStatus::Completed),
        },
        TranscriptItem::Error(error) => ThreadItem::Error {
            id: format!("{turn_id}-error-{index}"),
            message: error.message.clone(),
            status: Some(ThreadItemStatus::Failed),
        },
        other => ThreadItem::Raw {
            id: format!("{turn_id}-item-{index}"),
            payload: serde_json::to_value(other).unwrap_or(serde_json::Value::Null),
            status: Some(ThreadItemStatus::Completed),
        },
    }
}
