//! Waiting for a child turn to end.

use roder_api::events::{EventReceiver, RoderEvent, ThreadId, TurnId};
use roder_api::inference::{InferenceEvent, TokenUsage};
use roder_api::lifecycle::TurnLifecycleState;
use roder_api::transcript::TranscriptItem;
use tokio::sync::broadcast;

use crate::runtime::{FINAL_ANSWER_PHASE, Runtime};

#[derive(Debug, Default)]
pub(crate) struct TurnAnswer {
    pub text: String,
    pub usage: Option<TokenUsage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TurnEnd {
    Failed(String),
    Interrupted,
}

impl Runtime {
    /// Reads `events`, subscribed before the turn started, until the turn ends.
    ///
    /// The persisted `final_answer` item is authoritative. Streamed text is only
    /// a fallback for providers that end a turn without one.
    pub(crate) async fn turn_answer(
        &self,
        events: &mut EventReceiver,
        thread_id: &ThreadId,
        turn_id: &TurnId,
    ) -> Result<TurnAnswer, TurnEnd> {
        let mut final_answer = None;
        let mut streamed = String::new();
        loop {
            let envelope = match events.recv().await {
                Ok(envelope) => envelope,
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    // The end of the turn may be among the missed events.
                    if self.active_turn_for_thread(thread_id).await.as_ref() == Some(turn_id) {
                        continue;
                    }
                    let text = final_answer.unwrap_or(streamed);
                    return match self.recorded_end(thread_id, turn_id).await {
                        Some(TurnLifecycleState::Completed) if !text.is_empty() => {
                            Ok(TurnAnswer { text, usage: None })
                        }
                        Some(TurnLifecycleState::Interrupted) => Err(TurnEnd::Interrupted),
                        _ => Err(TurnEnd::Failed("lost track of the turn's answer".into())),
                    };
                }
                Err(broadcast::error::RecvError::Closed) => {
                    return Err(TurnEnd::Failed("the runtime shut down".into()));
                }
            };
            if envelope.thread_id.as_ref() != Some(thread_id)
                || envelope.turn_id.as_ref() != Some(turn_id)
            {
                continue;
            }
            match envelope.event {
                RoderEvent::TranscriptItemAppended(event) => {
                    if let Some(TranscriptItem::AssistantMessage(message)) = event.item
                        && message.phase.as_deref() == Some(FINAL_ANSWER_PHASE)
                    {
                        final_answer = Some(message.text);
                    }
                }
                RoderEvent::InferenceEventReceived(event) => {
                    if let InferenceEvent::MessageDelta(delta) = event.event {
                        streamed.push_str(&delta.text);
                    }
                }
                RoderEvent::TurnCompleted(event) => {
                    return Ok(TurnAnswer {
                        text: final_answer.unwrap_or(streamed),
                        usage: event.usage,
                    });
                }
                RoderEvent::TurnFailed(event) => return Err(TurnEnd::Failed(event.error)),
                RoderEvent::TurnInterrupted(_) => return Err(TurnEnd::Interrupted),
                _ => {}
            }
        }
    }

    async fn recorded_end(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
    ) -> Option<TurnLifecycleState> {
        let snapshot = self.turn_lifecycle_snapshot(thread_id).await.ok()?;
        let record = snapshot
            .records
            .iter()
            .rfind(|record| record.turn_id == *turn_id)?;
        Some(record.state)
    }
}
