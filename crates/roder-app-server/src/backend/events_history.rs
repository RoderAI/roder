use std::sync::Arc;

use roder_api::backend::BackendEvent;
use roder_api::events::{RoderEvent, TranscriptItemAppended};
use roder_api::transcript::TranscriptItem;
use roder_protocol::{Item, Thread, ThreadItemStatus, Turn};
use serde_json::json;
use time::OffsetDateTime;
use tokio::sync::RwLock;

use super::events::SessionEventSink;

pub(super) fn tool_input(thread: &Thread, turn: &str, tool: &str) -> Option<serde_json::Value> {
    thread
        .turns
        .as_ref()?
        .iter()
        .find(|item| item.id == turn)?
        .items
        .iter()
        .find_map(|item| match item {
            Item::ToolExecution { id, input, .. } if id == tool => input.clone(),
            _ => None,
        })
}

pub(super) async fn emit_transcript_item(
    runtime: &SessionEventSink<'_>,
    thread_id: &str,
    turn_id: &str,
    item: TranscriptItem,
    index: usize,
    timestamp: OffsetDateTime,
) {
    let item_type = match &item {
        TranscriptItem::UserMessage(_) => "user_message",
        _ => "assistant_message",
    };
    runtime
        .emit(RoderEvent::TranscriptItemAppended(TranscriptItemAppended {
            thread_id: thread_id.into(),
            turn_id: turn_id.into(),
            item_type: item_type.into(),
            item_index: Some(index),
            item: Some(item),
            timestamp,
        }))
        .await;
}

pub(super) async fn update_history(
    event: &BackendEvent,
    thread: &Arc<RwLock<Thread>>,
    active_turn_id: &str,
    now: OffsetDateTime,
) {
    let mut thread = thread.write().await;
    let turns = thread.turns.get_or_insert_with(Vec::new);
    if let BackendEvent::TurnStarted { turn_id } = event {
        if !turns.iter().any(|turn| turn.id == *turn_id) {
            turns.push(Turn {
                id: turn_id.clone(),
                items: vec![],
                items_view: "full".into(),
                status: "inProgress".into(),
                error: None,
                started_at: Some(now.unix_timestamp()),
                completed_at: None,
                duration_ms: None,
                usage: None,
                finish_reason: None,
            });
        }
        return;
    }
    let Some(turn) = turns.iter_mut().find(|turn| turn.id == active_turn_id) else {
        return;
    };
    match event {
        BackendEvent::Text(text) => {
            let id = format!("{active_turn_id}-agent-final_answer");
            if let Some(Item::AgentMessage { text: existing, .. }) = turn.items.iter_mut().find(
                |item| matches!(item, Item::AgentMessage { id: item_id, .. } if *item_id == id),
            ) {
                existing.push_str(text);
            } else {
                turn.items.push(Item::AgentMessage {
                    id,
                    text: text.clone(),
                    phase: None,
                    status: Some(ThreadItemStatus::InProgress),
                });
            }
        }
        BackendEvent::Reasoning(text) => {
            if let Some(Item::Reasoning { content, .. }) = turn.items.last_mut()
                && let Some(existing) = content.last_mut()
            {
                existing.push_str(text);
            } else {
                turn.items.push(Item::Reasoning {
                    id: format!("{active_turn_id}-reasoning-{}", turn.items.len()),
                    summary: Vec::new(),
                    content: vec![text.clone()],
                    status: Some(ThreadItemStatus::InProgress),
                });
            }
        }
        BackendEvent::ToolStarted { id, label, input } => turn.items.push(Item::ToolExecution {
            id: id.clone(),
            tool_call_id: id.clone(),
            tool_name: label.clone(),
            status: ThreadItemStatus::InProgress,
            input: input.clone(),
            output: None,
            error: None,
        }),
        BackendEvent::ToolOutput { id, text } => {
            if let Some(Item::ToolExecution { output, .. }) = turn.items.iter_mut().find(
                |item| matches!(item, Item::ToolExecution { id: item_id, .. } if item_id == id),
            ) {
                output.get_or_insert_with(String::new).push_str(text);
            }
        }
        BackendEvent::ToolFinished {
            id,
            summary,
            is_error,
            ..
        } => {
            if let Some(Item::ToolExecution { status, output, .. }) = turn.items.iter_mut().find(
                |item| matches!(item, Item::ToolExecution { id: item_id, .. } if item_id == id),
            ) {
                *status = if *is_error {
                    ThreadItemStatus::Failed
                } else {
                    ThreadItemStatus::Completed
                };
                if output.is_none() {
                    *output = Some(summary.clone());
                }
            }
        }
        BackendEvent::FileChanged { path, change_type } => turn.items.push(Item::Raw {
            id: format!("file-{}", turn.items.len()),
            payload: json!({"type":"fileChange","path":path,"changeType":change_type}),
            status: Some(ThreadItemStatus::Completed),
        }),
        BackendEvent::Usage(usage) => turn.usage = Some(usage.clone()),
        _ => {}
    }
}
