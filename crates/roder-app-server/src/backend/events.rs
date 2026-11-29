use roder_api::backend::{BackendEvent, BackendQueueUpdate, BackendUiUpdate};
use roder_api::events::{
    ApprovalRequested, ContextCompactionRecorded, ContextCompactionSkipped,
    ContextCompactionStarted, FileChanged, InferenceEventReceived, RoderEvent, ToolCallCompleted,
    ToolCallRequested, ToolOutputDelta, TranscriptItemAppended, TurnStarted, UserInputRequested,
    UserInputResolved,
};
use roder_api::inference::{InferenceEvent, MessageDelta, ReasoningDelta, TokenUsage};
use roder_api::reliability::{
    ReliabilityContext, ReliabilityErrorClass, ReliabilityRetryDecision, ReliabilityRetryRecorded,
};
use roder_api::transcript::{AssistantMessage, TranscriptItem, UserMessage};
use roder_core::Runtime;
use roder_protocol::{Item, Thread, ThreadItemStatus, Turn};
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;
use time::OffsetDateTime;
use tokio::sync::RwLock;

#[cfg(test)]
mod interrupted_tests;
mod sink;
mod terminal;

pub(super) use sink::SessionEventSink;
pub(super) use terminal::{TurnEnd, finish_turn};

// Event fan-out needs the per-turn mutable state plus shared runtime handles.
#[allow(clippy::too_many_arguments)]
pub(super) async fn emit_event(
    event: BackendEvent,
    thread_id: &str,
    turn_id: &mut String,
    output: &mut HashMap<String, String>,
    usage: &mut Option<TokenUsage>,
    thread: &Arc<RwLock<Thread>>,
    runtime: &SessionEventSink<'_>,
    routes: &Arc<RwLock<HashMap<String, String>>>,
) {
    let now = OffsetDateTime::now_utc();
    if let BackendEvent::QueueChanged(pending) = event {
        if !turn_id.is_empty() {
            runtime.live(RoderEvent::BackendQueueUpdated(BackendQueueUpdate {
                thread_id: thread_id.into(),
                turn_id: turn_id.clone(),
                pending,
            }));
        }
        return;
    }
    if let BackendEvent::Ui(action) = event {
        // UI hints are live-only and can contain unsent drafts.
        runtime.live(RoderEvent::BackendUiUpdated(BackendUiUpdate {
            thread_id: thread_id.into(),
            turn_id: (!turn_id.is_empty()).then(|| turn_id.clone()),
            action,
        }));
        return;
    }
    if let BackendEvent::ThreadNameChanged(name) = event {
        let mut thread = thread.write().await;
        thread.name = name;
        thread.updated_at = thread.updated_at.max(now.unix_timestamp());
        return;
    }
    update_history(&event, thread, turn_id, now).await;
    let id = turn_id.clone();
    let mut user_item = None;
    let event = match event {
        BackendEvent::TurnStarted { turn_id: started } => {
            *usage = None;
            *turn_id = started.clone();
            {
                let mut thread = thread.write().await;
                thread.status.kind = "active".into();
                thread.status.active_turn_id = Some(started.clone());
                user_item = thread
                    .turns
                    .as_deref()
                    .unwrap_or_default()
                    .iter()
                    .find(|turn| turn.id == started)
                    .and_then(|turn| {
                        turn.items.iter().find_map(|item| match item {
                            Item::UserMessage { text, images, .. } => {
                                Some(TranscriptItem::UserMessage(UserMessage::with_images(
                                    text,
                                    images.clone(),
                                )))
                            }
                            _ => None,
                        })
                    });
            }
            RoderEvent::TurnStarted(TurnStarted {
                thread_id: thread_id.into(),
                turn_id: started,
                runtime_profile: Default::default(),
                timestamp: now,
            })
        }
        BackendEvent::ThreadNameChanged(_)
        | BackendEvent::Ui(_)
        | BackendEvent::QueueChanged(_) => return,
        BackendEvent::RetryScheduled {
            attempt,
            max_attempts,
            delay_ms,
            details,
        } => {
            if id.is_empty() {
                return;
            }
            let thread = thread.read().await;
            RoderEvent::ReliabilityRetryRecorded(ReliabilityRetryRecorded {
                context: ReliabilityContext {
                    thread_id: thread_id.into(),
                    turn_id: id,
                    provider: Some(thread.model_provider.clone()),
                    model: Some(thread.model.clone()),
                    ..Default::default()
                },
                error_class: ReliabilityErrorClass::ProviderError,
                decision: ReliabilityRetryDecision::Retry,
                attempt,
                max_attempts,
                delay_ms,
                details,
                timestamp: now,
            })
        }
        BackendEvent::QueuedInputDelivered(message) => {
            let mut thread = thread.write().await;
            let Some(turn) = thread.turns.iter_mut().flatten().find(|turn| turn.id == id) else {
                return;
            };
            let index = turn.items.len().max(1);
            turn.items.push(Item::UserMessage {
                id: crate::item_stream::streamed_user_item_id(&id, index),
                text: message.text.clone(),
                images: message.images.clone(),
                status: Some(ThreadItemStatus::Completed),
            });
            thread.message_count = Some(thread.message_count.unwrap_or_default().saturating_add(1));
            drop(thread);
            emit_transcript_item(
                runtime,
                thread_id,
                &id,
                TranscriptItem::UserMessage(message),
                index,
                now,
            )
            .await;
            return;
        }
        BackendEvent::Text(text) => RoderEvent::InferenceEventReceived(InferenceEventReceived {
            thread_id: thread_id.into(),
            turn_id: id,
            event: InferenceEvent::MessageDelta(MessageDelta { text, phase: None }),
            timestamp: now,
        }),
        BackendEvent::Reasoning(text) => {
            RoderEvent::InferenceEventReceived(InferenceEventReceived {
                thread_id: thread_id.into(),
                turn_id: id,
                event: InferenceEvent::ReasoningDelta(ReasoningDelta { text }),
                timestamp: now,
            })
        }
        BackendEvent::CompactionStarted => {
            RoderEvent::ContextCompactionStarted(ContextCompactionStarted {
                thread_id: thread_id.into(),
                turn_id: id,
                original_item_count: 0,
                original_estimated_tokens: 0,
                timestamp: now,
            })
        }
        BackendEvent::CompactionFinished(result) if result.compacted => {
            RoderEvent::ContextCompactionRecorded(ContextCompactionRecorded {
                thread_id: thread_id.into(),
                turn_id: id,
                original_item_count: 0,
                original_estimated_tokens: result.estimated_tokens_before,
                compacted_item_count: 0,
                compacted_estimated_tokens: result.estimated_tokens_after,
                file_backed: false,
                strategy: Some("backend".into()),
                pruned_tool_count: None,
                duration_ms: None,
                timestamp: now,
            })
        }
        BackendEvent::CompactionFinished(result) => {
            RoderEvent::ContextCompactionSkipped(ContextCompactionSkipped {
                thread_id: thread_id.into(),
                turn_id: id,
                reason: result
                    .reason
                    .unwrap_or_else(|| "backend skipped compaction".into()),
                estimated_tokens: result.estimated_tokens_before,
                threshold: None,
                pruned_tool_count: None,
                timestamp: now,
            })
        }
        BackendEvent::Usage(tokens) => {
            *usage = Some(tokens.clone());
            RoderEvent::InferenceEventReceived(InferenceEventReceived {
                thread_id: thread_id.into(),
                turn_id: id,
                event: InferenceEvent::Usage(tokens),
                timestamp: now,
            })
        }
        BackendEvent::ProviderMetadata(metadata) => {
            RoderEvent::InferenceEventReceived(InferenceEventReceived {
                thread_id: thread_id.into(),
                turn_id: id,
                event: InferenceEvent::ProviderMetadata(metadata),
                timestamp: now,
            })
        }
        BackendEvent::ToolStarted {
            id: tool_id,
            label,
            input,
        } => RoderEvent::ToolCallRequested(ToolCallRequested {
            thread_id: thread_id.into(),
            turn_id: id,
            tool_id,
            tool_name: label,
            display_payload: input,
            timestamp: now,
        }),
        BackendEvent::ToolOutput { id: tool_id, text } => {
            output.entry(tool_id.clone()).or_default().push_str(&text);
            runtime
                .emit(RoderEvent::ToolOutputDelta(ToolOutputDelta {
                    thread_id: thread_id.into(),
                    turn_id: id,
                    tool_id,
                    delta: text,
                    timestamp: now,
                }))
                .await;
            return;
        }
        BackendEvent::ToolFinished {
            id: tool_id,
            label,
            summary,
            is_error,
        } => RoderEvent::ToolCallCompleted(ToolCallCompleted {
            thread_id: thread_id.into(),
            turn_id: id.clone(),
            tool_id: tool_id.clone(),
            tool_name: Some(label),
            display_payload: tool_input(&*thread.read().await, &id, &tool_id),
            is_error,
            output: output.remove(&tool_id).or(Some(summary)),
            timestamp: now,
        }),
        BackendEvent::FileChanged { path, change_type } => RoderEvent::FileChanged(FileChanged {
            thread_id: thread_id.into(),
            turn_id: id,
            path,
            change_type,
            timestamp: now,
        }),
        BackendEvent::Approval {
            request_id,
            description,
        } => {
            routes
                .write()
                .await
                .insert(request_id.clone(), thread_id.into());
            RoderEvent::ApprovalRequested(ApprovalRequested {
                thread_id: thread_id.into(),
                turn_id: id,
                approval_id: request_id.clone(),
                tool_id: request_id,
                tool_name: "Agent tool".into(),
                reason: Some(description),
                timestamp: now,
            })
        }
        BackendEvent::Question {
            request_id,
            questions,
        } => {
            routes
                .write()
                .await
                .insert(request_id.clone(), thread_id.into());
            let questions = questions.into_iter().map(|q| {
                let mut question = json!({
                    "id":q.id,"header":"Agent","question":q.text,
                    "options":q.options.into_iter().map(|label| json!({"label":label,"description":""})).collect::<Vec<_>>()
                });
                if let Some(input) = q.text_input {
                    question["textInput"] = json!(input);
                }
                question
            }).collect::<Vec<_>>();
            RoderEvent::UserInputRequested(UserInputRequested {
                thread_id: thread_id.into(),
                turn_id: id,
                request_id,
                questions: json!(questions),
                timestamp: now,
            })
        }
        BackendEvent::QuestionExpired { request_id } => {
            let mut routes = routes.write().await;
            if routes
                .get(&request_id)
                .is_none_or(|owner| owner != thread_id)
            {
                return;
            }
            routes.remove(&request_id);
            RoderEvent::UserInputResolved(UserInputResolved {
                thread_id: thread_id.into(),
                turn_id: id,
                request_id,
                answers: json!({}),
                timestamp: now,
            })
        }
        BackendEvent::TurnFinished {
            turn_id: finished,
            status,
        } => {
            turn_id.clear();
            finish_turn(
                thread,
                runtime,
                routes,
                finished,
                TurnEnd::Reported(status),
                usage.take(),
                now,
            )
            .await
        }
        BackendEvent::Notice(message) => {
            if id.is_empty() {
                return;
            }
            RoderEvent::InferenceEventReceived(InferenceEventReceived {
                thread_id: thread_id.into(),
                turn_id: id,
                event: InferenceEvent::MessageDelta(MessageDelta {
                    text: format!("\n{message}\n"),
                    phase: None,
                }),
                timestamp: now,
            })
        }
    };
    runtime.emit(event).await;
    if let Some(item) = user_item {
        emit_transcript_item(runtime, thread_id, turn_id, item, 0, now).await;
    }
}

fn tool_input(thread: &Thread, turn: &str, tool: &str) -> Option<serde_json::Value> {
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

async fn emit_transcript_item(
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

async fn update_history(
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
