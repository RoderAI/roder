use super::*;

impl Runtime {
    pub async fn emit(&self, mut event: RoderEvent) -> EventEnvelope {
        self.account_usage_event(&mut event).await;
        self.dispatch_local_hook_lifecycle(&event).await;
        if let Some(record) = Self::lifecycle_record_for_event(&event) {
            let _ = self.persist_turn_lifecycle_record(&record).await;
        }
        let envelope = self.bus.emit(event);
        if let (Some(store), Some(thread_id)) = (&self.thread_store, envelope.thread_id.as_ref())
            && should_persist_thread_event(thread_id)
        {
            let _ = store.append_event(thread_id, &envelope).await;
        }
        self.dispatch_event_sinks(&envelope).await;
        envelope
    }

    pub(super) async fn dispatch_local_hook_lifecycle(&self, event: &RoderEvent) {
        // SessionStart belongs to the session, not the turn: firing it from
        // TurnStarted re-ran setup hooks on every user message. ThreadCreated
        // and ThreadLoaded carry no turn id, so they borrow a synthetic one the
        // way the SessionEnd path does.
        let session_turn_id = SESSION_HOOK_TURN_ID.to_string();
        let (thread_id, turn_id, name, matcher, input) = match event {
            RoderEvent::ThreadCreated(event) => (
                &event.thread_id,
                &session_turn_id,
                "SessionStart",
                Some("startup"),
                serde_json::json!({"source":"startup"}),
            ),
            RoderEvent::ThreadLoaded(event) => (
                &event.thread_id,
                &session_turn_id,
                "SessionStart",
                Some("resume"),
                serde_json::json!({"source":"resume"}),
            ),
            RoderEvent::TurnCompleted(event) => (
                &event.thread_id,
                &event.turn_id,
                "Stop",
                None,
                serde_json::json!({"finishReason":event.finish_reason}),
            ),
            RoderEvent::TurnFailed(event) => (
                &event.thread_id,
                &event.turn_id,
                "Stop",
                None,
                serde_json::json!({"error":event.error}),
            ),
            RoderEvent::ContextCompactionStarted(event) => (
                &event.thread_id,
                &event.turn_id,
                "PreCompact",
                None,
                serde_json::json!({"originalItemCount":event.original_item_count,"originalEstimatedTokens":event.original_estimated_tokens}),
            ),
            RoderEvent::ContextCompactionRecorded(event) => (
                &event.thread_id,
                &event.turn_id,
                "PostCompact",
                None,
                serde_json::json!({"compactedItemCount":event.compacted_item_count,"compactedEstimatedTokens":event.compacted_estimated_tokens}),
            ),
            RoderEvent::SubagentStarted(event) => (
                &event.parent_thread_id,
                &event.parent_turn_id,
                "SubagentStart",
                Some(event.agent_type.as_str()),
                serde_json::json!({"subagentThreadId":event.thread_id,"agentType":event.agent_type,"description":event.description}),
            ),
            RoderEvent::SubagentCompleted(event) => (
                &event.parent_thread_id,
                &event.parent_turn_id,
                "SubagentStop",
                Some(event.agent_type.as_str()),
                serde_json::json!({"subagentThreadId":event.thread_id,"agentType":event.agent_type,"exitReason":event.exit_reason}),
            ),
            RoderEvent::SubagentFailed(event) => (
                &event.parent_thread_id,
                &event.parent_turn_id,
                "SubagentStop",
                Some(event.agent_type.as_str()),
                serde_json::json!({"subagentThreadId":event.thread_id,"agentType":event.agent_type,"error":event.error}),
            ),
            _ => return,
        };
        // One SessionStart per session, whichever event opened it.
        if name == "SessionStart" && !self.claim_session_hook_start(thread_id).await {
            return;
        }
        let workspace = self.config.read().await.workspace.clone();
        crate::hooks::run_lifecycle(
            self,
            thread_id,
            turn_id,
            workspace.as_deref(),
            name,
            matcher,
            input,
        )
        .await;
    }

    /// Claim the single `SessionStart` dispatch for a thread, returning whether
    /// this caller won it.
    pub(crate) async fn claim_session_hook_start(&self, thread_id: &ThreadId) -> bool {
        self.session_hook_started
            .write()
            .await
            .insert(thread_id.clone())
    }

    /// Records a projected thread item event and persists it through the configured thread store.
    ///
    /// App-server protocol notification bridges currently call this after translating runtime
    /// events into item events. Headless runtime consumers that subscribe to `RoderEvent` directly
    /// must make the same call if they need the derived item event stream persisted.
    pub async fn record_thread_item_event_kind(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        timestamp: OffsetDateTime,
        kind: ThreadItemEventKind,
    ) -> anyhow::Result<ThreadItemEvent> {
        let seq = self.next_thread_item_event_seq(thread_id).await?;
        let item_event = ThreadItemEvent {
            seq,
            event_id: uuid::Uuid::new_v4().to_string(),
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            timestamp,
            event: kind,
        };
        if let Some(store) = &self.thread_store {
            store.append_item_event(thread_id, &item_event).await?;
        }
        self.remember_thread_item_event(&item_event).await?;
        Ok(item_event)
    }

    pub(super) async fn next_thread_item_event_seq(
        &self,
        thread_id: &ThreadId,
    ) -> anyhow::Result<u64> {
        self.ensure_thread_item_cache(thread_id).await?;
        Ok(self
            .thread_item_cache
            .lock()
            .await
            .next_item_event_seq(thread_id))
    }

    pub async fn thread_item_exists(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        item_id: &str,
    ) -> anyhow::Result<bool> {
        self.ensure_thread_item_cache(thread_id).await?;
        Ok(self
            .thread_item_cache
            .lock()
            .await
            .thread_item_exists(thread_id, turn_id, item_id))
    }

    /// True when the item's latest lifecycle event in this turn is a completion.
    pub async fn thread_item_completed(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        item_id: &str,
    ) -> anyhow::Result<bool> {
        self.ensure_thread_item_cache(thread_id).await?;
        Ok(self
            .thread_item_cache
            .lock()
            .await
            .thread_item_completed(thread_id, turn_id, item_id))
    }

    pub async fn current_reasoning_item_id(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
    ) -> anyhow::Result<Option<String>> {
        self.ensure_thread_item_cache(thread_id).await?;
        Ok(self
            .thread_item_cache
            .lock()
            .await
            .current_reasoning_item_id(thread_id, turn_id))
    }

    pub(super) async fn remember_thread_item_event(
        &self,
        item_event: &ThreadItemEvent,
    ) -> anyhow::Result<()> {
        self.ensure_thread_item_cache(&item_event.thread_id).await?;
        self.thread_item_cache
            .lock()
            .await
            .remember_item_event(item_event);
        Ok(())
    }

    pub async fn latest_transcript_item_index(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
    ) -> anyhow::Result<Option<usize>> {
        self.ensure_thread_item_cache(thread_id).await?;
        Ok(self
            .thread_item_cache
            .lock()
            .await
            .latest_transcript_item_index(thread_id, turn_id))
    }

    pub(super) async fn next_transcript_item_index(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
    ) -> anyhow::Result<usize> {
        self.ensure_thread_item_cache(thread_id).await?;
        Ok(self
            .thread_item_cache
            .lock()
            .await
            .next_transcript_item_index(thread_id, turn_id))
    }

    pub(super) async fn remember_transcript_item_index(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        item_index: usize,
    ) -> anyhow::Result<()> {
        self.ensure_thread_item_cache(thread_id).await?;
        self.thread_item_cache
            .lock()
            .await
            .remember_transcript_item_index(thread_id, turn_id, item_index);
        Ok(())
    }

    pub(super) async fn ensure_thread_item_cache(
        &self,
        thread_id: &ThreadId,
    ) -> anyhow::Result<()> {
        if self
            .thread_item_cache
            .lock()
            .await
            .contains_thread(thread_id)
        {
            return Ok(());
        }

        let snapshot = if let Some(store) = &self.thread_store {
            store.load_thread(thread_id).await?
        } else {
            None
        };
        self.thread_item_cache.lock().await.ensure_thread(
            thread_id,
            ThreadItemCacheEntry::from_snapshot(snapshot.as_ref()),
        );
        Ok(())
    }

    pub(crate) async fn persist_turn_item(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        item: &TranscriptItem,
    ) -> anyhow::Result<()> {
        let item_index = self.next_transcript_item_index(thread_id, turn_id).await?;
        self.emit(turn_item_event(thread_id, turn_id, item, item_index))
            .await;
        self.remember_transcript_item_index(thread_id, turn_id, item_index)
            .await?;
        Ok(())
    }
}

pub(super) fn turn_item_event(
    thread_id: &ThreadId,
    turn_id: &TurnId,
    item: &TranscriptItem,
    item_index: usize,
) -> RoderEvent {
    RoderEvent::TranscriptItemAppended(TranscriptItemAppended {
        thread_id: thread_id.clone(),
        turn_id: turn_id.clone(),
        item_type: match item {
            TranscriptItem::UserMessage(message) if message.is_context_block() => "context_block",
            TranscriptItem::UserMessage(_) => "user_message",
            TranscriptItem::AssistantMessage(_) => "assistant_message",
            TranscriptItem::ReasoningSummary(_) => "reasoning_summary",
            TranscriptItem::ToolCall(_) => "tool_call",
            TranscriptItem::ToolResult(_) => "tool_result",
            TranscriptItem::FileChange(_) => "file_change",
            TranscriptItem::ContextCompaction(_) => "context_compaction",
            TranscriptItem::Error(_) => "error",
            TranscriptItem::ProviderMetadata(_) => "provider_metadata",
        }
        .to_string(),
        item_index: Some(item_index),
        item: Some(item.clone()),
        timestamp: OffsetDateTime::now_utc(),
    })
}

pub(super) fn should_persist_thread_event(thread_id: &str) -> bool {
    !is_synthetic_event_thread_id(thread_id)
}
