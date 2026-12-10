use super::types::TurnState;
use super::*;

impl Runtime {
    pub(super) async fn finish_turn(
        self: &Arc<Self>,
        mut state: TurnState,
        idle_expiry: Option<tokio::time::Instant>,
    ) -> anyhow::Result<TurnRunOutcome> {
        if let Some(metadata) = state.final_provider_metadata {
            let item = TranscriptItem::ProviderMetadata(metadata);
            self.persist_turn_item(&state.req.thread_id, &state.turn_id, &item)
                .await?;
            state.transcript.push(item);
        }

        let (cleanup, ownership) = self.await_provider_turn_cleanup(&state.turn_id).await;
        self.record_turn_lifecycle_with_ownership(
            state.req.thread_id.clone(),
            state.turn_id.clone(),
            TurnLifecycleState::Completed,
            cleanup,
            None,
            ownership,
        )
        .await;
        if let Some(expires) = idle_expiry
            && (cleanup == TurnCleanupState::Completed
                || ownership == TurnCleanupOwnership::RuntimeTaskOnly)
        {
            self.schedule_idle_compaction(
                &state.req.thread_id,
                &state.turn_id,
                state.provider,
                state.model,
                state.transcript,
                expires,
            )
            .await;
        }
        // Hosts start their next turn on TurnCompleted; that must not join this one.
        self.mark_turn_finishing(&state.turn_id).await;
        self.emit(RoderEvent::TurnCompleted(TurnCompleted {
            thread_id: state.req.thread_id.clone(),
            turn_id: state.turn_id.clone(),
            usage: None,
            finish_reason: state.turn_finish_reason,
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;
        self.complete_team_member_turn_with_result(
            &state.req.thread_id,
            &state.turn_id,
            TeamMemberStatus::Completed,
            (!state.final_assistant_text.is_empty()).then_some(state.final_assistant_text),
            None,
        )
        .await?;
        Ok(TurnRunOutcome::Completed)
    }
}
