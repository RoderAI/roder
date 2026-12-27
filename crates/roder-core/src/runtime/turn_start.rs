use super::*;

#[path = "turn_start/persistence.rs"]
mod persistence;

impl Runtime {
    pub fn start_turn(
        self: &Arc<Self>,
        req: StartTurnRequest,
    ) -> BoxFuture<'_, anyhow::Result<TurnId>> {
        Box::pin(async move {
            self.start_turn_admitted(req, false, None)
                .await?
                .ok_or_else(|| anyhow::anyhow!("explicit turn was not admitted"))
        })
    }

    pub(crate) fn start_goal_turn_if_idle(
        self: &Arc<Self>,
        req: StartTurnRequest,
    ) -> BoxFuture<'_, anyhow::Result<Option<TurnId>>> {
        self.start_turn_admitted(req, true, None)
    }

    pub(crate) fn start_event_turn_if_idle(
        self: &Arc<Self>,
        req: StartTurnRequest,
        subscription_id: String,
    ) -> BoxFuture<'_, anyhow::Result<Option<TurnId>>> {
        self.start_turn_admitted(req, false, Some(subscription_id))
    }

    fn start_turn_admitted(
        self: &Arc<Self>,
        mut req: StartTurnRequest,
        goal_only: bool,
        event_subscription: Option<String>,
    ) -> BoxFuture<'_, anyhow::Result<Option<TurnId>>> {
        Box::pin(async move {
            let _thread_admission = self.thread_admission(&req.thread_id).await;
            // A saved conversation may have moved since the caller resolved
            // its root. Never steer or execute a stale request in another project.
            if should_persist_thread_event(&req.thread_id)
                && let Some(metadata) = self.load_thread_metadata(&req.thread_id).await?
                && metadata.workspace_id.is_some()
                && metadata.workspace != req.workspace
            {
                anyhow::bail!("thread workspace changed, refresh the thread before continuing");
            }
            let event_only = event_subscription.is_some();
            // One turn per thread. A host's idle check can race a turn that
            // registered while this request waited for admission (for example a
            // replayed late steer), so re-check under admission: let a finishing
            // turn tear down, then join a turn that is still running. This runs
            // before the global turn admission, which teardown may need.
            if !goal_only && !event_only {
                self.wait_for_finishing_turns(&req.thread_id).await;
                if let Some(turn_id) = self
                    .steer_active_turn_if_present(&req.thread_id, &req.message, &req.images)
                    .await?
                {
                    return Ok(Some(turn_id));
                }
            }
            let turn_admission = self.turn_admission.lock().await;
            if let Some(id) = &event_subscription {
                if self
                    .thread_activity(&req.thread_id)
                    .await
                    .active_turn_id
                    .is_some()
                {
                    return Ok(None);
                }
                // Resolve after admission, so a just-finished user turn supplies current settings.
                let Some(mut current) = self
                    .thread_events
                    .delivery_request(&req.thread_id, id)
                    .await
                else {
                    return Ok(None);
                };
                current.message = req.message;
                current.developer_context = req.developer_context;
                req = current;
                if self
                    .thread_goal_get(&req.thread_id)
                    .await?
                    .is_some_and(|goal| {
                        matches!(
                            goal.status,
                            roder_api::goals::ThreadGoalStatus::BudgetLimited
                                | roder_api::goals::ThreadGoalStatus::Paused
                        )
                    })
                {
                    return Ok(None);
                }
            }
            let _goal_admission = if goal_only {
                if self.has_active_turn_for_thread(&req.thread_id).await {
                    return Ok(None);
                }
                let Some((guard, goal)) = self.goals.admit_continuation(&req.thread_id).await?
                else {
                    return Ok(None);
                };
                if let Some(previous) = self.goals.continuation_request(&req.thread_id).await {
                    req = previous;
                }
                req.message = crate::goals::continuation_prompt(&goal);
                Some(guard)
            } else {
                None
            };
            self.ensure_execution_authority()?;
            anyhow::ensure!(
                self.accepting_turns.load(Ordering::Acquire),
                "runtime is quiescing and cannot accept new turns"
            );
            req.workspace = validate_thread_workspace(&req.workspace)?;
            let team_member = self.teams.member_for_thread(&req.thread_id).await;
            if event_only
                && team_member
                    .as_ref()
                    .is_some_and(|(_, member)| member.status == TeamMemberStatus::Closed)
            {
                return Ok(None);
            }
            let cfg = self.config.read().await.clone();
            let provider = req
                .provider_override
                .clone()
                .unwrap_or_else(|| cfg.default_provider.clone());
            self.engine_for(&provider)?;
            self.cancel_idle_compaction(&req.thread_id).await;
            let turn_id = uuid::Uuid::new_v4().to_string();
            let mut initial_mailbox_ack = None;
            if let Some((team_id, member)) = &team_member {
                let pending = self
                    .teams
                    .reserve_pending_mailbox_messages(team_id, &member.id, &turn_id)
                    .await?;
                if !pending.is_empty()
                    && let Some(team) = self.read_team(team_id).await
                {
                    let mailbox = format_mailbox_messages(&team, &pending);
                    req.message = if req.message.trim().is_empty() {
                        mailbox
                    } else {
                        format!("{mailbox}\n\n[Direct task input]\n{}", req.message)
                    };
                    initial_mailbox_ack = Some(MailboxDeliveryAck {
                        team_id: team_id.clone(),
                        message_ids: pending.iter().map(|message| message.id.clone()).collect(),
                    });
                }
            }
            let start_events = match self
                .prepare_turn_start(&req, &turn_id, cfg.runtime_profile)
                .await
            {
                Ok(events) => events,
                Err(error) => {
                    self.teams
                        .release_mailbox_reservations_for_turn(&turn_id)
                        .await;
                    return Err(error);
                }
            };

            let team_status = if let Some((team_id, member)) = &team_member {
                let updated = match self
                    .teams
                    .update_member(team_id, &member.id, |member| {
                        member.current_turn_id = Some(turn_id.clone());
                        member.status = TeamMemberStatus::Running;
                        member.final_message = None;
                        member.terminal_error = None;
                    })
                    .await
                {
                    Ok(updated) => updated,
                    Err(error) => {
                        drop(start_events);
                        self.teams
                            .release_mailbox_reservations_for_turn(&turn_id)
                            .await;
                        self.record_rejected_turn(&req.thread_id, &turn_id).await;
                        return Err(error);
                    }
                };
                updated
                    .members
                    .into_iter()
                    .find(|candidate| candidate.id == member.id)
                    .map(|member| {
                        RoderEvent::TeamMemberStatusChanged(TeamMemberStatusChanged {
                            team_id: team_id.clone(),
                            member_id: member.id,
                            member_thread_id: member.thread_id,
                            status: TeamMemberStatus::Running,
                            timestamp: OffsetDateTime::now_utc(),
                        })
                    })
            } else {
                None
            };
            if !event_only {
                self.thread_events.remember(&req).await;
            }
            self.active_turn_contexts.write().await.insert(
                turn_id.clone(),
                InheritedTurnContext {
                    workspace: req.workspace.clone(),
                    instructions: req.instructions.clone(),
                    developer_context: req.developer_context.clone(),
                },
            );
            if let Some(status) = team_status {
                self.emit(status).await;
            }
            let (abort_handle, abort_registration) = AbortHandle::new_pair();
            let drain = Arc::new(TurnDrainHandle::new(req.thread_id.clone()));
            let (steer_changed, steering) = tokio::sync::watch::channel(0);
            let active = ActiveTurnHandle {
                thread_id: req.thread_id.clone(),
                abort: abort_handle,
                steers: Arc::new(Mutex::new(Vec::new())),
                steer_changed,
                drain,
            };
            self.goals.remember_turn_options(&req).await;
            let runtime = Arc::clone(self);
            let turn_req = req;
            let followup_options = StartTurnRequest {
                message: String::new(),
                images: Vec::new(),
                ..turn_req.clone()
            };
            let thread_id_for_task = turn_req.thread_id.clone();
            let turn_id_for_task = turn_id.clone();
            runtime.initialize_turn_usage(&turn_id).await;
            self.active_turns
                .write()
                .await
                .insert(turn_id.clone(), active);
            let start_events = start_events.map(|prepared| {
                let envelope = prepared.envelope().clone();
                prepared.publish();
                envelope
            });
            tokio::spawn(async move {
                for envelope in &start_events {
                    runtime.dispatch_event_sinks(envelope).await;
                }
                // Pick up mail accepted between the initial reservation and active
                // turn registration. New sends can now steer this turn directly.
                if let Some((team_id, member)) = &team_member
                    && let Err(error) = runtime
                        .deliver_pending_team_mailbox(
                            team_id,
                            &member.id,
                            thread_id_for_task.clone(),
                            turn_id_for_task.clone(),
                        )
                        .await
                {
                    warn_stderr!(
                        "could not pick up pending team mail for turn {turn_id_for_task}: {error}"
                    );
                }
                let result = Abortable::new(
                    runtime.run_turn(
                        turn_req,
                        turn_id_for_task.clone(),
                        initial_mailbox_ack,
                        steering,
                        goal_only,
                    ),
                    abort_registration,
                )
                .await;
                runtime.mark_turn_finishing(&turn_id_for_task).await;
                /*
                 * A failed sibling in a parallel tool batch drops in-flight external tool
                 * futures (`try_join_all` in `route_tool_calls`), stranding their
                 * `pending_external_tool_calls` entries. Sweep before reporting the turn
                 * outcome so every `thread/toolExecutionRequested` gets a terminal
                 * resolution; on clean completion the map holds nothing for this turn.
                 */
                runtime
                    .cancel_pending_external_tool_calls_for_turn(&turn_id_for_task)
                    .await;
                let completed = matches!(&result, Ok(Ok(TurnRunOutcome::Completed)));
                if let Err(error) = runtime
                    .sync_turn_goal_usage(&thread_id_for_task, &turn_id_for_task)
                    .await
                {
                    warn_stderr!("failed to finalize turn token budget: {error}");
                }
                let stopped_status = match &result {
                    Ok(Err(error)) => Some(crate::goals::status_after_error(error)),
                    Ok(Ok(TurnRunOutcome::Stopped)) => {
                        Some(roder_api::goals::ThreadGoalStatus::Blocked)
                    }
                    Err(_) => Some(roder_api::goals::ThreadGoalStatus::Paused),
                    _ => None,
                };
                if let Err(error) = runtime
                    .goals
                    .finish_turn(&thread_id_for_task, &turn_id_for_task, stopped_status)
                    .await
                {
                    warn_stderr!("failed to finalize goal accounting: {error}");
                }
                match &result {
                    Ok(Err(err)) => {
                        let (cleanup, ownership) =
                            runtime.await_provider_turn_cleanup(&turn_id_for_task).await;
                        // This wrapper owns terminal failure emission for returned errors.
                        runtime
                            .emit(RoderEvent::TurnFailed(TurnFailed {
                                thread_id: thread_id_for_task.clone(),
                                turn_id: turn_id_for_task.clone(),
                                error: err.to_string(),
                                error_kind: err
                                    .downcast_ref::<roder_api::provider_error::ProviderFailure>()
                                    .map(|failure| failure.kind.retry_cause().to_string()),
                                usage: None,
                                timestamp: OffsetDateTime::now_utc(),
                            }))
                            .await;
                        runtime
                            .record_turn_lifecycle_with_ownership(
                                thread_id_for_task.clone(),
                                turn_id_for_task.clone(),
                                TurnLifecycleState::Failed,
                                cleanup,
                                Some(TurnLifecycleReason::ProviderFailure),
                                ownership,
                            )
                            .await;
                        let _ = runtime
                            .complete_team_member_turn_with_result(
                                &thread_id_for_task,
                                &turn_id_for_task,
                                TeamMemberStatus::Failed,
                                None,
                                Some(err.to_string()),
                            )
                            .await;
                    }
                    Ok(Ok(TurnRunOutcome::Stopped)) => {
                        let (cleanup, ownership) =
                            runtime.await_provider_turn_cleanup(&turn_id_for_task).await;
                        runtime
                            .record_turn_lifecycle_with_ownership(
                                thread_id_for_task.clone(),
                                turn_id_for_task.clone(),
                                TurnLifecycleState::Failed,
                                cleanup,
                                Some(TurnLifecycleReason::ProviderFailure),
                                ownership,
                            )
                            .await;
                        let _ = runtime
                            .complete_team_member_turn_with_result(
                                &thread_id_for_task,
                                &turn_id_for_task,
                                TeamMemberStatus::Failed,
                                None,
                                Some("turn stopped before completion".to_string()),
                            )
                            .await;
                    }
                    Err(_) => {
                        let reason = if let Some(handle) = runtime
                            .turn_drains
                            .read()
                            .await
                            .get(&turn_id_for_task)
                            .cloned()
                        {
                            handle
                                .interrupt_reason
                                .lock()
                                .await
                                .unwrap_or(TurnLifecycleReason::RuntimeFailure)
                        } else {
                            TurnLifecycleReason::RuntimeFailure
                        };
                        let (cleanup, ownership) =
                            runtime.await_provider_turn_cleanup(&turn_id_for_task).await;
                        runtime
                            .record_turn_lifecycle_with_ownership(
                                thread_id_for_task.clone(),
                                turn_id_for_task.clone(),
                                TurnLifecycleState::Interrupted,
                                cleanup,
                                Some(reason),
                                ownership,
                            )
                            .await;
                        runtime
                            .emit(RoderEvent::TurnInterrupted(TurnInterrupted {
                                thread_id: thread_id_for_task.clone(),
                                turn_id: turn_id_for_task.clone(),
                                usage: None,
                                timestamp: OffsetDateTime::now_utc(),
                            }))
                            .await;
                        let _ = runtime
                            .complete_team_member_turn_with_result(
                                &thread_id_for_task,
                                &turn_id_for_task,
                                TeamMemberStatus::Interrupted,
                                None,
                                None,
                            )
                            .await;
                    }
                    Ok(Ok(TurnRunOutcome::Completed)) => {}
                }
                let unconsumed_steers =
                    runtime.take_unconsumed_turn_steers(&turn_id_for_task).await;
                runtime
                    .teams
                    .release_mailbox_reservations_for_turn(&turn_id_for_task)
                    .await;
                runtime.turn_usage.lock().await.remove(&turn_id_for_task);
                if let Some(drain) = runtime.turn_drains.write().await.remove(&turn_id_for_task) {
                    drain.completed.store(true, Ordering::Release);
                    drain.completed_notify.notify_waiters();
                }
                runtime
                    .active_turn_selections
                    .write()
                    .await
                    .remove(&turn_id_for_task);
                runtime
                    .active_turn_contexts
                    .write()
                    .await
                    .remove(&turn_id_for_task);
                if !completed {
                    // Completion paths above consume registered provider cleanup
                    // handles. A setup failure before an engine can stream has no
                    // such handle; this is a harmless final defensive sweep.
                    let _ = runtime.provider_turn_cleanups.lock().map(|mut cleanups| {
                        cleanups.remove(&turn_id_for_task);
                    });
                }
                runtime.active_turns_changed.notify_waiters();
                // User input the turn never consumed becomes the next turn, which
                // takes precedence over an automatic goal continuation.
                let replayed = runtime
                    .replay_unconsumed_turn_steers(followup_options, unconsumed_steers)
                    .await
                    .unwrap_or(false);
                if completed && !replayed {
                    let _ = runtime
                        .continue_active_goal_after_turn(thread_id_for_task)
                        .await;
                }
            });
            drop(turn_admission);
            Ok(Some(turn_id))
        })
    }
}

#[cfg(test)]
#[path = "turn_start/tests.rs"]
mod tests;
