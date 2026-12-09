use super::*;

impl Runtime {
    pub(crate) async fn has_active_turn_for_thread(&self, thread_id: &ThreadId) -> bool {
        self.active_turns
            .read()
            .await
            .values()
            .any(|handle| &handle.thread_id == thread_id)
    }

    /// Number of currently running turns across all threads. Hosted runtime
    /// pools use this to avoid evicting tenants with active work.
    pub async fn active_turn_count(&self) -> usize {
        self.active_turns.read().await.len()
    }

    pub async fn active_turn_for_thread(&self, thread_id: &ThreadId) -> Option<TurnId> {
        self.active_turns
            .read()
            .await
            .iter()
            .find_map(|(turn_id, handle)| (&handle.thread_id == thread_id).then(|| turn_id.clone()))
    }

    pub async fn thread_activity(&self, thread_id: &ThreadId) -> ThreadActivity {
        let active_turn_id = self.active_turn_for_thread(thread_id).await;
        let draining_turn_id = if active_turn_id.is_none() {
            self.turn_drains
                .read()
                .await
                .iter()
                .find_map(|(turn_id, drain)| {
                    (&drain.thread_id == thread_id).then(|| turn_id.clone())
                })
        } else {
            None
        };
        let Some(active_turn_id) = active_turn_id.or(draining_turn_id) else {
            return ThreadActivity::default();
        };

        let mut active_flags = Vec::new();
        {
            let pending_approvals = self.pending_tool_approvals.lock().await;
            if pending_approvals
                .values()
                .any(|pending| &pending.thread_id == thread_id && pending.turn_id == active_turn_id)
            {
                active_flags.push("approvalRequired".to_string());
            }
        }
        {
            let pending_inputs = self.pending_user_inputs.lock().await;
            if pending_inputs
                .values()
                .any(|pending| &pending.thread_id == thread_id && pending.turn_id == active_turn_id)
            {
                active_flags.push("userInputRequired".to_string());
            }
        }
        {
            let pending_external = self.pending_external_tool_calls.lock().await;
            if pending_external
                .values()
                .any(|pending| &pending.thread_id == thread_id && pending.turn_id == active_turn_id)
            {
                active_flags.push("externalToolPending".to_string());
            }
        }
        let interrupting = self
            .active_turns
            .read()
            .await
            .get(&active_turn_id)
            .is_some_and(|handle| handle.drain.interrupt_requested.load(Ordering::Acquire))
            || self
                .turn_drains
                .read()
                .await
                .get(&active_turn_id)
                .is_some_and(|drain| drain.interrupt_requested.load(Ordering::Acquire));
        if interrupting {
            active_flags.push("interrupting".to_string());
        }
        if self.pending_plan_exit().await.is_some_and(|pending| {
            &pending.thread_id == thread_id && pending.turn_id == active_turn_id
        }) {
            active_flags.push("planExitRequired".to_string());
        }

        ThreadActivity {
            active_turn_id: Some(active_turn_id),
            active_flags,
        }
    }

    pub async fn interrupt_turn(&self, thread_id: ThreadId, turn_id: TurnId) -> anyhow::Result<()> {
        self.interrupt_turn_with_reason(thread_id, turn_id, TurnLifecycleReason::UserInterrupt)
            .await
    }

    pub(super) async fn interrupt_turn_with_reason(
        &self,
        thread_id: ThreadId,
        turn_id: TurnId,
        reason: TurnLifecycleReason,
    ) -> anyhow::Result<()> {
        let handle = self.active_turns.write().await.remove(&turn_id);
        if let Some(handle) = handle {
            if handle
                .drain
                .interrupt_requested
                .swap(true, Ordering::AcqRel)
            {
                return Ok(());
            }
            *handle.drain.interrupt_reason.lock().await = Some(reason);
            self.turn_drains
                .write()
                .await
                .insert(turn_id.clone(), handle.drain.clone());
            let ownership = self.provider_cleanup_ownership(&turn_id);
            self.record_turn_lifecycle_with_ownership(
                thread_id.clone(),
                turn_id.clone(),
                TurnLifecycleState::InterruptRequested,
                TurnCleanupState::Requested,
                Some(reason),
                ownership,
            )
            .await;
            handle.abort.abort();
            // The old turn is no longer steerable. Make its unacknowledged mail
            // available before a replacement turn can be started after this call.
            self.teams
                .release_mailbox_reservations_for_turn(&turn_id)
                .await;
            self.sync_turn_goal_usage(&thread_id, &turn_id).await?;
            if reason == TurnLifecycleReason::UserInterrupt {
                self.thread_events.remove_thread(&thread_id).await;
                self.goals
                    .finish_turn(
                        &thread_id,
                        &turn_id,
                        Some(roder_api::goals::ThreadGoalStatus::Paused),
                    )
                    .await?;
            }
            self.active_turns_changed.notify_waiters();
        }
        self.active_turn_selections.write().await.remove(&turn_id);
        self.cancel_pending_external_tool_calls_for_turn(&turn_id)
            .await;
        Ok(())
    }

    pub async fn steer_turn(
        &self,
        thread_id: ThreadId,
        turn_id: TurnId,
        message: String,
        images: Vec<InputImage>,
    ) -> anyhow::Result<()> {
        self.enqueue_turn_steer(thread_id, turn_id, message, images, None)
            .await
    }

    /// Select and enqueue under the same map guard. An idle thread has
    /// accepted nothing, so turn/start can safely take its new-turn path.
    /// A finishing turn is skipped: input it never consumes would be replayed
    /// with its settings rather than the ones the caller asked for, so
    /// `start_turn` waits for its teardown and starts a real turn instead.
    pub async fn steer_active_turn_if_present(
        &self,
        thread_id: &ThreadId,
        message: &str,
        images: &[InputImage],
    ) -> anyhow::Result<Option<TurnId>> {
        let turns = self.active_turns.read().await;
        let Some(id) = turns.iter().find_map(|(id, handle)| {
            (&handle.thread_id == thread_id && !handle.drain.finishing.load(Ordering::Acquire))
                .then(|| id.clone())
        }) else {
            return Ok(None);
        };
        self.enqueue_turn_steer_locked(
            turns,
            thread_id.clone(),
            id.clone(),
            message.to_owned(),
            images.to_vec(),
            None,
        )
        .await?;
        Ok(Some(id))
    }

    pub(super) async fn mark_turn_finishing(&self, turn_id: &TurnId) {
        if let Some(handle) = self.active_turns.read().await.get(turn_id) {
            handle.drain.finishing.store(true, Ordering::Release);
        }
    }

    /// Wait until no turn on the thread is between its terminal event and
    /// teardown. Callers hold thread admission, which teardown never takes.
    pub(super) async fn wait_for_finishing_turns(&self, thread_id: &ThreadId) {
        loop {
            let changed = self.active_turns_changed.notified();
            let finishing = self.active_turns.read().await.values().any(|handle| {
                &handle.thread_id == thread_id && handle.drain.finishing.load(Ordering::Acquire)
            });
            if !finishing {
                return;
            }
            changed.await;
        }
    }

    pub(crate) async fn has_pending_turn_steers(&self, turn_id: &TurnId) -> bool {
        let active = self.active_turns.read().await.get(turn_id).cloned();
        let Some(active) = active else {
            return false;
        };
        !active.steers.lock().await.is_empty()
    }

    pub(super) async fn steer_turn_with_mailbox_ack(
        &self,
        thread_id: ThreadId,
        turn_id: TurnId,
        message: String,
        message_ids: Vec<String>,
        team_id: TeamId,
    ) -> anyhow::Result<()> {
        self.enqueue_turn_steer(
            thread_id,
            turn_id,
            message,
            Vec::new(),
            Some(MailboxDeliveryAck {
                team_id,
                message_ids,
            }),
        )
        .await
    }

    pub(super) async fn enqueue_turn_steer(
        &self,
        thread_id: ThreadId,
        turn_id: TurnId,
        message: String,
        images: Vec<InputImage>,
        mailbox_ack: Option<MailboxDeliveryAck>,
    ) -> anyhow::Result<()> {
        self.enqueue_turn_steer_locked(
            self.active_turns.read().await,
            thread_id,
            turn_id,
            message,
            images,
            mailbox_ack,
        )
        .await
    }

    pub(super) async fn enqueue_turn_steer_locked(
        &self,
        active_turns: tokio::sync::RwLockReadGuard<'_, HashMap<TurnId, ActiveTurnHandle>>,
        thread_id: ThreadId,
        turn_id: TurnId,
        message: String,
        images: Vec<InputImage>,
        mailbox_ack: Option<MailboxDeliveryAck>,
    ) -> anyhow::Result<()> {
        let message = message.trim().to_string();
        if message.is_empty() && images.is_empty() {
            return Ok(());
        }

        // Hold the map guard while pushing: teardown drains steers under the
        // write lock, so a steer can never land in an already-removed handle.
        let Some(active) = active_turns.get(&turn_id) else {
            anyhow::bail!("no active turn to steer");
        };
        anyhow::ensure!(
            active.thread_id == thread_id,
            "turn does not belong to thread"
        );
        {
            let mut steers = active.steers.lock().await;
            steers.push(QueuedTurnSteer {
                message: UserMessage::with_images(message.clone(), images),
                mailbox_ack,
            });
            active
                .steer_changed
                .send_modify(|generation| *generation = generation.wrapping_add(1));
        }
        drop(active_turns);
        self.emit(RoderEvent::TurnSteered(TurnSteered {
            thread_id,
            turn_id,
            message,
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;
        Ok(())
    }

    pub(super) async fn append_steers(
        &self,
        req: &StartTurnRequest,
        turn_id: &TurnId,
        transcript: &mut Vec<TranscriptItem>,
        steers: Vec<QueuedTurnSteer>,
    ) -> anyhow::Result<()> {
        for queued in steers {
            let mut steer = queued.message;
            steer.text = steer.text.trim().to_string();
            if steer.text.is_empty() && steer.images.is_empty() {
                continue;
            }
            let item = TranscriptItem::UserMessage(steer);
            self.persist_turn_item(&req.thread_id, turn_id, &item)
                .await?;
            transcript.push(item);
            if let Some(ack) = queued.mailbox_ack {
                self.teams
                    .mark_mailbox_messages_delivered(&ack.team_id, turn_id, &ack.message_ids)
                    .await?;
            }
        }
        Ok(())
    }
}
