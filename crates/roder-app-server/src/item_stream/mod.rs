use roder_api::events::{EventEnvelope, RoderEvent, ThreadId, TurnId};
use roder_api::inference::InferenceEvent;
use roder_api::thread::{ThreadItem, ThreadItemEventKind, ThreadItemStatus};
use roder_core::Runtime;
use roder_protocol::JsonRpcNotification;

use time::OffsetDateTime;

use crate::notifications;

#[cfg(test)]
mod delta_tests;
mod mapping;
#[cfg(test)]
mod tests;

use mapping::{
    item_event_kind_from_transcript_item, item_event_kinds_from_inference_event,
    item_id_for_inference_event,
};

pub(crate) async fn item_stream_notifications_for_event(
    runtime: &Runtime,
    envelope: &EventEnvelope,
) -> anyhow::Result<Vec<JsonRpcNotification>> {
    let Some((thread_id, turn_id, timestamp, kinds)) =
        item_event_kinds_for_event(runtime, envelope).await?
    else {
        return Ok(Vec::new());
    };

    let mut notifications_out = Vec::new();
    for kind in kinds {
        let recorded = runtime
            .record_thread_item_event_kind(&thread_id, &turn_id, timestamp, kind)
            .await?;
        if let Some(notification) = notifications::thread_item_event_notification(&recorded) {
            notifications_out.push(notification);
        }
    }
    Ok(notifications_out)
}

async fn item_event_kinds_for_event(
    runtime: &Runtime,
    envelope: &EventEnvelope,
) -> anyhow::Result<Option<(ThreadId, TurnId, OffsetDateTime, Vec<ThreadItemEventKind>)>> {
    match &envelope.event {
        RoderEvent::ToolCallRequested(event) => {
            if runtime
                .thread_item_exists(&event.thread_id, &event.turn_id, &event.tool_id)
                .await?
            {
                return Ok(None);
            }
            Ok(Some((
                event.thread_id.clone(),
                event.turn_id.clone(),
                event.timestamp,
                vec![ThreadItemEventKind::ItemStarted {
                    item: ThreadItem::ToolExecution {
                        id: event.tool_id.clone(),
                        tool_call_id: event.tool_id.clone(),
                        tool_name: event.tool_name.clone(),
                        status: ThreadItemStatus::InProgress,
                        input: event.display_payload.clone(),
                        output: None,
                        error: None,
                    },
                }],
            )))
        }
        RoderEvent::ToolCallCompleted(event) => {
            if runtime
                .thread_item_completed(&event.thread_id, &event.turn_id, &event.tool_id)
                .await?
            {
                return Ok(None);
            }
            // Chrome thumbnails belong to the live native view only. A
            // completion can also arrive before its transcript projection.
            let mut input = event.display_payload.clone();
            if let Some(fields) = input.as_mut().and_then(serde_json::Value::as_object_mut) {
                fields.remove("chromePreview");
            }
            Ok(Some((
                event.thread_id.clone(),
                event.turn_id.clone(),
                event.timestamp,
                vec![ThreadItemEventKind::ItemCompleted {
                    item: ThreadItem::ToolExecution {
                        id: event.tool_id.clone(),
                        tool_call_id: event.tool_id.clone(),
                        tool_name: event
                            .tool_name
                            .clone()
                            .unwrap_or_else(|| "Codex tool".into()),
                        status: if event.is_error {
                            ThreadItemStatus::Failed
                        } else {
                            ThreadItemStatus::Completed
                        },
                        input,
                        output: event.output.clone(),
                        error: None,
                    },
                }],
            )))
        }
        RoderEvent::InferenceEventReceived(event) => {
            let item_id = if matches!(event.event, InferenceEvent::ReasoningDelta(_)) {
                reasoning_item_id_for_delta(runtime, &event.thread_id, &event.turn_id).await?
            } else {
                let Some(item_id) = item_id_for_inference_event(&event.turn_id, &event.event)
                else {
                    return Ok(None);
                };
                item_id
            };
            let mut item_exists = runtime
                .thread_item_exists(&event.thread_id, &event.turn_id, &item_id)
                .await?;
            // Agent message ids are turn-scoped. Text that streams after the
            // previous message with this id completed (for example after a
            // tool call) is a new message, so start a fresh item rather than
            // appending to the finished one.
            if item_exists
                && matches!(event.event, InferenceEvent::MessageDelta(_))
                && runtime
                    .thread_item_completed(&event.thread_id, &event.turn_id, &item_id)
                    .await?
            {
                item_exists = false;
            }
            let kinds = item_event_kinds_from_inference_event(&event.event, &item_id, item_exists);
            Ok(Some((
                event.thread_id.clone(),
                event.turn_id.clone(),
                event.timestamp,
                kinds,
            )))
        }
        RoderEvent::TranscriptItemAppended(event) => {
            let Some(item) = &event.item else {
                return Ok(None);
            };
            match item {
                roder_api::transcript::TranscriptItem::ToolCall(call)
                    if runtime
                        .thread_item_exists(&event.thread_id, &event.turn_id, &call.id)
                        .await? =>
                {
                    return Ok(None);
                }
                roder_api::transcript::TranscriptItem::ToolResult(result)
                    if runtime
                        .thread_item_completed(&event.thread_id, &event.turn_id, &result.id)
                        .await? =>
                {
                    return Ok(None);
                }
                _ => {}
            }
            let item_index = if let Some(item_index) = event.item_index {
                item_index
            } else {
                runtime
                    .latest_transcript_item_index(&event.thread_id, &event.turn_id)
                    .await?
                    .unwrap_or(0)
            };
            Ok(Some((
                event.thread_id.clone(),
                event.turn_id.clone(),
                event.timestamp,
                vec![item_event_kind_from_transcript_item(
                    event, item_index, item,
                )],
            )))
        }
        RoderEvent::InferenceRoutingDecision(event) => Ok(Some((
            event.thread_id.clone(),
            event.turn_id.clone(),
            event.timestamp,
            vec![ThreadItemEventKind::ItemCompleted {
                item: ThreadItem::RoutingDecision {
                    id: routing_decision_item_id(&event.turn_id, event.round_index),
                    decision: event.clone(),
                    status: Some(ThreadItemStatus::Completed),
                },
            }],
        ))),
        RoderEvent::ContextCompactionStarted(event) => Ok(Some((
            event.thread_id.clone(),
            event.turn_id.clone(),
            event.timestamp,
            vec![ThreadItemEventKind::ItemStarted {
                item: ThreadItem::Compaction {
                    id: compaction_item_id(&event.turn_id),
                    summary: format!(
                        "Compacting context... ({} items, ~{} tokens)",
                        event.original_item_count,
                        format_compact_token_count(u64::from(event.original_estimated_tokens))
                    ),
                    status: Some(ThreadItemStatus::InProgress),
                },
            }],
        ))),
        RoderEvent::ContextCompactionRecorded(event) => Ok(Some((
            event.thread_id.clone(),
            event.turn_id.clone(),
            event.timestamp,
            vec![ThreadItemEventKind::ItemCompleted {
                item: ThreadItem::Compaction {
                    id: compaction_item_id(&event.turn_id),
                    summary: format_compaction_summary(
                        event.original_estimated_tokens,
                        event.compacted_estimated_tokens,
                        event.duration_ms,
                    ),
                    status: Some(ThreadItemStatus::Completed),
                },
            }],
        ))),
        RoderEvent::ContextCompactionSkipped(event) => {
            let id = compaction_item_id(&event.turn_id);
            if !runtime
                .thread_item_exists(&event.thread_id, &event.turn_id, &id)
                .await?
                || runtime
                    .thread_item_completed(&event.thread_id, &event.turn_id, &id)
                    .await?
            {
                return Ok(None);
            }
            Ok(Some((
                event.thread_id.clone(),
                event.turn_id.clone(),
                event.timestamp,
                vec![ThreadItemEventKind::ItemCompleted {
                    item: ThreadItem::Compaction {
                        id,
                        summary: format!("Context compaction skipped: {}", event.reason),
                        status: Some(ThreadItemStatus::Failed),
                    },
                }],
            )))
        }
        _ => Ok(None),
    }
}

fn format_compact_token_count(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        let floored_tenths = tokens / 100_000;
        return format!("{}.{}M", floored_tenths / 10, floored_tenths % 10);
    }
    if tokens >= 1_000 {
        return format!("{}K", tokens / 1_000);
    }
    tokens.to_string()
}

fn format_compaction_duration_ms(duration_ms: u64) -> String {
    if duration_ms < 1_000 {
        format!("{duration_ms}ms")
    } else if duration_ms < 10_000 {
        format!("{:.1}s", duration_ms as f64 / 1_000.0)
    } else {
        format!("{}s", duration_ms / 1_000)
    }
}

fn format_compaction_summary(
    tokens_before: u32,
    tokens_after: u32,
    duration_ms: Option<u64>,
) -> String {
    let before = format_compact_token_count(u64::from(tokens_before));
    let after = format_compact_token_count(u64::from(tokens_after));
    match duration_ms {
        Some(ms) => format!(
            "Context compacted: ~{before} → ~{after} tokens in {}",
            format_compaction_duration_ms(ms)
        ),
        None => format!("Context compacted: ~{before} → ~{after} tokens"),
    }
}

async fn reasoning_item_id_for_delta(
    runtime: &Runtime,
    thread_id: &ThreadId,
    turn_id: &TurnId,
) -> anyhow::Result<String> {
    if let Some(item_id) = runtime
        .current_reasoning_item_id(thread_id, turn_id)
        .await?
    {
        return Ok(item_id);
    }

    let base_id = agent_message_item_id(turn_id, Some("reasoning"));
    if !runtime
        .thread_item_exists(thread_id, turn_id, &base_id)
        .await?
    {
        return Ok(base_id);
    }

    for segment in 2.. {
        let item_id = format!("{base_id}-{segment}");
        if !runtime
            .thread_item_exists(thread_id, turn_id, &item_id)
            .await?
        {
            return Ok(item_id);
        }
    }
    unreachable!("unbounded reasoning segment ids should always have a next value")
}

pub(crate) fn streamed_user_item_id(turn_id: &str, index: usize) -> String {
    if index == 0 {
        format!("{turn_id}-user")
    } else {
        format!("{turn_id}-user-{index}")
    }
}

pub(super) fn agent_message_item_id(turn_id: &str, phase: Option<&str>) -> String {
    format!("{}-agent-{}", turn_id, phase.unwrap_or("final_answer"))
}

pub(super) fn compaction_item_id(turn_id: &str) -> String {
    format!("{turn_id}-compaction")
}

fn routing_decision_item_id(turn_id: &str, round_index: u32) -> String {
    format!("{turn_id}-routing-decision-{round_index}")
}
