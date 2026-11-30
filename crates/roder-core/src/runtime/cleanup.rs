use super::*;

impl Runtime {
    pub(crate) fn accepting_thread_events(&self) -> bool {
        self.accepting_turns.load(Ordering::Acquire)
    }

    pub fn subscribe_events(&self) -> tokio::sync::broadcast::Receiver<EventEnvelope> {
        self.bus.subscribe()
    }

    /// Returns process-local, redacted lifecycle health counters. The snapshot
    /// intentionally has fixed fields and contains no provider, command,
    /// process, thread, or turn identifiers.
    pub fn lifecycle_metrics(&self) -> LifecycleMetricsSnapshot {
        LifecycleMetricsSnapshot {
            shutdown_drain_count: self.lifecycle_shutdown_drains.load(Ordering::Acquire) as u64,
            clean_shutdown_count: self.lifecycle_clean_shutdowns.load(Ordering::Acquire) as u64,
            deadline_exceeded_count: self.lifecycle_deadline_exceeded.load(Ordering::Acquire)
                as u64,
            persistence_failed_count: self
                .lifecycle_persistence_failed_drains
                .load(Ordering::Acquire) as u64,
            restart_reconciliation_count: self
                .lifecycle_restart_reconciliations
                .load(Ordering::Acquire) as u64,
            lifecycle_persistence_failure_count: self
                .lifecycle_persistence_failures
                .load(Ordering::Acquire) as u64,
            shutdown_drain_duration_ms_total: self
                .lifecycle_shutdown_drain_duration_ms_total
                .load(Ordering::Acquire) as u64,
            provider_cleanup_confirmed_count: self
                .provider_cleanup_confirmed
                .load(Ordering::Acquire) as u64,
            provider_cleanup_timed_out_count: self
                .provider_cleanup_timed_out
                .load(Ordering::Acquire) as u64,
            provider_cleanup_unknown_count: self.provider_cleanup_unknown.load(Ordering::Acquire)
                as u64,
        }
    }

    pub(super) async fn persist_turn_lifecycle_record(&self, record: &TurnLifecycleRecord) -> bool {
        let Some(store) = &self.thread_store else {
            return true;
        };
        let state = match record.extension_state() {
            Ok(state) => state,
            Err(_) => {
                self.lifecycle_persistence_failures
                    .fetch_add(1, Ordering::AcqRel);
                return false;
            }
        };
        // Lifecycle diagnostics must not turn a provider result into a failed
        // turn merely because a third-party store lacks extension-state support.
        // JSONL/Postgres stores persist this append-only record atomically at
        // their own storage boundary.
        if store
            .append_extension_state(&record.thread_id, &state)
            .await
            .is_err()
        {
            self.lifecycle_persistence_failures
                .fetch_add(1, Ordering::AcqRel);
            return false;
        }
        true
    }

    pub(super) async fn record_turn_lifecycle(
        &self,
        thread_id: ThreadId,
        turn_id: TurnId,
        state: TurnLifecycleState,
        cleanup: TurnCleanupState,
        reason: Option<TurnLifecycleReason>,
    ) -> TurnLifecycleRecord {
        self.record_turn_lifecycle_with_ownership(
            thread_id,
            turn_id,
            state,
            cleanup,
            reason,
            TurnCleanupOwnership::RuntimeTaskOnly,
        )
        .await
    }

    pub(super) async fn record_turn_lifecycle_with_ownership(
        &self,
        thread_id: ThreadId,
        turn_id: TurnId,
        state: TurnLifecycleState,
        cleanup: TurnCleanupState,
        reason: Option<TurnLifecycleReason>,
        ownership: TurnCleanupOwnership,
    ) -> TurnLifecycleRecord {
        let record = TurnLifecycleRecord::new(
            thread_id,
            turn_id,
            state,
            cleanup,
            reason,
            OffsetDateTime::now_utc(),
        )
        .with_ownership(ownership);
        let _ = self.persist_turn_lifecycle_record(&record).await;
        self.emit(RoderEvent::TurnLifecycleUpdated(record.clone()))
            .await;
        record
    }

    pub(crate) fn register_provider_turn_cleanup(
        &self,
        turn_id: &TurnId,
        cleanup: Arc<dyn ProviderTurnCleanup>,
    ) {
        if let Ok(mut cleanups) = self.provider_turn_cleanups.lock() {
            cleanups.insert(turn_id.clone(), cleanup);
        }
    }

    pub(super) fn provider_cleanup_ownership(&self, turn_id: &TurnId) -> TurnCleanupOwnership {
        self.provider_turn_cleanups
            .lock()
            .ok()
            .and_then(|cleanups| cleanups.get(turn_id).cloned())
            .map(|cleanup| cleanup.ownership())
            .unwrap_or(TurnCleanupOwnership::RuntimeTaskOnly)
    }

    pub(super) async fn await_provider_turn_cleanup(
        &self,
        turn_id: &TurnId,
    ) -> (TurnCleanupState, TurnCleanupOwnership) {
        let cleanup = self
            .provider_turn_cleanups
            .lock()
            .ok()
            .and_then(|mut cleanups| cleanups.remove(turn_id));
        let Some(cleanup) = cleanup else {
            return (
                TurnCleanupState::Unknown,
                TurnCleanupOwnership::RuntimeTaskOnly,
            );
        };
        let ownership = cleanup.ownership();
        match tokio::time::timeout(PROVIDER_CLEANUP_TIMEOUT, cleanup.wait_for_cleanup()).await {
            Ok(Ok(())) => {
                self.provider_cleanup_confirmed
                    .fetch_add(1, Ordering::AcqRel);
                (
                    TurnCleanupState::Completed,
                    TurnCleanupOwnership::ProviderCleanupConfirmed,
                )
            }
            Ok(Err(_)) => {
                self.provider_cleanup_unknown.fetch_add(1, Ordering::AcqRel);
                (TurnCleanupState::Unknown, ownership)
            }
            Err(_) => {
                self.provider_cleanup_timed_out
                    .fetch_add(1, Ordering::AcqRel);
                (TurnCleanupState::TimedOut, ownership)
            }
        }
    }

    pub(super) fn record_lifecycle_drain_outcome(
        &self,
        started_at: tokio::time::Instant,
        outcome: &RuntimeDrainOutcome,
    ) {
        self.lifecycle_shutdown_drains
            .fetch_add(1, Ordering::AcqRel);
        self.lifecycle_shutdown_drain_duration_ms_total.fetch_add(
            started_at.elapsed().as_millis().min(usize::MAX as u128) as usize,
            Ordering::AcqRel,
        );
        match outcome {
            RuntimeDrainOutcome::Clean { .. } => {
                self.lifecycle_clean_shutdowns
                    .fetch_add(1, Ordering::AcqRel);
            }
            RuntimeDrainOutcome::DeadlineExceeded { .. } => {
                self.lifecycle_deadline_exceeded
                    .fetch_add(1, Ordering::AcqRel);
            }
            RuntimeDrainOutcome::PersistenceFailed { .. } => {
                self.lifecycle_persistence_failed_drains
                    .fetch_add(1, Ordering::AcqRel);
            }
        }
    }

    pub(super) fn lifecycle_record_for_event(event: &RoderEvent) -> Option<TurnLifecycleRecord> {
        match event {
            // Admission persists Running before returning the turn receipt.
            // The task's later TurnStarted event must not overwrite an
            // interrupt request received between admission and task startup.
            RoderEvent::TurnStarted(_) => None,
            // `run_turn` persists completed turns after it has awaited a
            // registered provider cleanup handle. Do not let the generic event
            // projection overwrite that acknowledgement with an unproven state.
            RoderEvent::TurnCompleted(_) => None,
            // Some failure paths already have an event before the turn wrapper
            // reaches its cleanup acknowledgement. Preserve a durable fallback
            // reason here; the wrapper appends a later record with the more
            // precise cleanup outcome when a provider registered one.
            RoderEvent::TurnFailed(event) => Some(TurnLifecycleRecord::new(
                event.thread_id.clone(),
                event.turn_id.clone(),
                TurnLifecycleState::Failed,
                TurnCleanupState::Unknown,
                Some(if event.error_kind.as_deref() == Some("deadline_timeout") {
                    TurnLifecycleReason::DeadlineExceeded
                } else {
                    TurnLifecycleReason::ProviderFailure
                }),
                event.timestamp,
            )),
            RoderEvent::TurnDeadlineExceeded(_) | RoderEvent::TurnInterrupted(_) => None,
            RoderEvent::TurnLifecycleUpdated(_) => None,
            _ => None,
        }
    }

    pub async fn drain_active_turns(&self, timeout: std::time::Duration) -> RuntimeDrainOutcome {
        let started_at = tokio::time::Instant::now();
        let persistence_failures_before =
            self.lifecycle_persistence_failures.load(Ordering::Acquire);
        let turn_admission = self.turn_admission.lock().await;
        self.accepting_turns.store(false, Ordering::Release);
        let active = self
            .active_turns
            .read()
            .await
            .iter()
            .map(|(turn_id, handle)| (turn_id.clone(), handle.thread_id.clone()))
            .collect::<Vec<_>>();
        let draining = self
            .turn_drains
            .read()
            .await
            .iter()
            .map(|(turn_id, drain)| (turn_id.clone(), drain.thread_id.clone()))
            .collect::<Vec<_>>();
        drop(turn_admission);

        let mut interrupted_turns = std::collections::BTreeMap::new();
        for (turn_id, thread_id) in active.iter().chain(draining.iter()) {
            interrupted_turns.insert(turn_id.clone(), thread_id.clone());
        }
        let interrupted_turn_ids = interrupted_turns.keys().cloned().collect::<Vec<_>>();
        for (turn_id, thread_id) in active {
            let _ = self
                .interrupt_turn_with_reason(thread_id, turn_id, TurnLifecycleReason::Shutdown)
                .await;
        }

        let wait_for_empty = async {
            loop {
                let notified = self.active_turns_changed.notified();
                if self.active_turns.read().await.is_empty()
                    && self.turn_drains.read().await.is_empty()
                {
                    return;
                }
                notified.await;
            }
        };
        let outcome = if tokio::time::timeout(timeout, wait_for_empty).await.is_ok() {
            if self.lifecycle_persistence_failures.load(Ordering::Acquire)
                > persistence_failures_before
            {
                RuntimeDrainOutcome::PersistenceFailed {
                    interrupted_turn_ids,
                    remaining_turn_ids: Vec::new(),
                }
            } else {
                RuntimeDrainOutcome::Clean {
                    interrupted_turn_ids,
                }
            }
        } else {
            let active_remaining = self
                .active_turns
                .read()
                .await
                .iter()
                .map(|(turn_id, handle)| (turn_id.clone(), handle.drain.clone()))
                .collect::<Vec<_>>();
            let draining_remaining = self
                .turn_drains
                .read()
                .await
                .iter()
                .map(|(turn_id, drain)| (turn_id.clone(), drain.clone()))
                .collect::<Vec<_>>();
            let remaining = active_remaining
                .into_iter()
                .chain(draining_remaining)
                .collect::<std::collections::BTreeMap<_, _>>();
            let remaining_turn_ids = remaining.keys().cloned().collect::<Vec<_>>();
            for turn_id in &remaining_turn_ids {
                let handle = remaining
                    .get(turn_id)
                    .expect("remaining turn ID must have a drain handle");
                self.record_turn_lifecycle(
                    handle.thread_id.clone(),
                    turn_id.clone(),
                    TurnLifecycleState::InterruptRequested,
                    TurnCleanupState::TimedOut,
                    Some(TurnLifecycleReason::Shutdown),
                )
                .await;
            }
            if self.lifecycle_persistence_failures.load(Ordering::Acquire)
                > persistence_failures_before
            {
                RuntimeDrainOutcome::PersistenceFailed {
                    interrupted_turn_ids,
                    remaining_turn_ids,
                }
            } else {
                RuntimeDrainOutcome::DeadlineExceeded {
                    interrupted_turn_ids,
                    remaining_turn_ids,
                }
            }
        };
        self.record_lifecycle_drain_outcome(started_at, &outcome);
        outcome
    }

    /// Enables turn submission after a prior drain attempt. This is intended
    /// for embedders that keep a runtime alive after a bounded drain timeout.
    pub fn resume_accepting_turns(&self) {
        self.accepting_turns.store(true, Ordering::Release);
    }

    pub async fn turn_lifecycle_snapshot(
        &self,
        thread_id: &ThreadId,
    ) -> anyhow::Result<TurnLifecycleSnapshot> {
        let Some(store) = &self.thread_store else {
            return Ok(TurnLifecycleSnapshot::default());
        };
        let extension_states = store.load_extension_states(thread_id).await?;
        Ok(turn_lifecycle_snapshot(&extension_states))
    }
}
