use super::*;
use roder_api::events::{TurnCompleted, TurnFailed, TurnInterrupted};

pub(in crate::backend) enum TurnEnd {
    Reported(String),
    Disconnected(String),
}

pub(in crate::backend) async fn finish_turn(
    thread: &RwLock<Thread>,
    runtime: &SessionEventSink<'_>,
    routes: &crate::backend::RequestRoutes,
    turn_id: String,
    end: TurnEnd,
    usage: Option<TokenUsage>,
    now: OffsetDateTime,
) -> RoderEvent {
    let (status, failure) = match &end {
        TurnEnd::Reported(status) if matches!(status.as_str(), "completed" | "interrupted") => {
            (status.as_str(), None)
        }
        TurnEnd::Reported(error) => ("failed", Some((error, "backend_failed"))),
        TurnEnd::Disconnected(error) => ("failed", Some((error, "backend_disconnected"))),
    };
    let disconnect = matches!(end, TurnEnd::Disconnected(_));
    let mut interrupted_tools = Vec::new();
    let (thread_id, assistant_item) = {
        let mut thread = thread.write().await;
        let thread_id = thread.id.clone();
        thread.status.kind = "idle".into();
        thread.status.active_flags.clear();
        thread.status.active_turn_id = None;
        let assistant_item = thread
            .turns
            .as_deref_mut()
            .unwrap_or_default()
            .iter_mut()
            .find(|turn| turn.id == turn_id)
            .and_then(|turn| {
                turn.status = status.into();
                turn.error = failure.map(|(message, _)| json!(message));
                turn.completed_at = Some(now.unix_timestamp());
                let mut assistant_item = None;
                for item in &mut turn.items {
                    match item {
                        Item::AgentMessage { text, status, .. } => {
                            *status = Some(ThreadItemStatus::Completed);
                            assistant_item.get_or_insert_with(|| {
                                TranscriptItem::AssistantMessage(AssistantMessage {
                                    text: text.clone(),
                                    phase: None,
                                })
                            });
                        }
                        Item::Reasoning { status, .. } => {
                            *status = Some(ThreadItemStatus::Completed)
                        }
                        Item::ToolExecution {
                            id,
                            tool_name,
                            input,
                            output,
                            status,
                            error,
                            ..
                        } if disconnect && *status == ThreadItemStatus::InProgress => {
                            *status = ThreadItemStatus::Failed;
                            *error = failure.map(|(message, _)| message.clone());
                            interrupted_tools.push(ToolCallCompleted {
                                thread_id: thread_id.clone(),
                                turn_id: turn_id.clone(),
                                tool_id: id.clone(),
                                tool_name: Some(tool_name.clone()),
                                display_payload: input.clone(),
                                is_error: true,
                                output: output.clone(),
                                timestamp: now,
                            });
                        }
                        _ => {}
                    }
                }
                assistant_item
            });
        (thread_id, assistant_item)
    };
    routes
        .write()
        .await
        .retain(|_, owner| owner.thread_id() != thread_id);
    for tool in interrupted_tools {
        runtime.emit(RoderEvent::ToolCallCompleted(tool)).await;
    }
    if let Some(item) = assistant_item {
        emit_transcript_item(runtime, &thread_id, &turn_id, item, 0, now).await;
    }
    match failure {
        Some((error, kind)) => RoderEvent::TurnFailed(TurnFailed {
            thread_id,
            turn_id,
            error: error.clone(),
            error_kind: Some(kind.into()),
            usage,
            timestamp: now,
        }),
        None if status == "interrupted" => RoderEvent::TurnInterrupted(TurnInterrupted {
            thread_id,
            turn_id,
            usage,
            timestamp: now,
        }),
        None => RoderEvent::TurnCompleted(TurnCompleted {
            thread_id,
            turn_id,
            usage,
            finish_reason: None,
            timestamp: now,
        }),
    }
}
