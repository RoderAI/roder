use super::*;

impl Runtime {
    pub async fn pending_prompts(
        &self,
        thread_id: &ThreadId,
    ) -> (Vec<ApprovalRequested>, Vec<UserInputRequested>) {
        let mut approvals: Vec<_> = self
            .pending_tool_approvals
            .lock()
            .await
            .values()
            .filter(|a| &a.thread_id == thread_id)
            .map(|a| a.prompt.clone())
            .collect();
        let mut questions: Vec<_> = self
            .pending_user_inputs
            .lock()
            .await
            .values()
            .filter(|q| &q.thread_id == thread_id)
            .map(|q| q.prompt.clone())
            .collect();
        approvals.sort_by_key(|a| a.timestamp);
        questions.sort_by_key(|q| q.timestamp);
        (approvals, questions)
    }

    pub async fn pending_plan_exit(&self) -> Option<PendingPlanExit> {
        let mut pending = self.pending_plan_exit.write().await;
        let current = pending.clone()?;
        if !current.is_expired(OffsetDateTime::now_utc()) {
            return Some(current);
        }
        *pending = None;
        drop(pending);
        let mode = self
            .effective_policy_mode_for_thread(&current.thread_id)
            .await;
        self.emit_plan_exit_resolved(&current, false, mode).await;
        None
    }

    pub async fn record_pending_plan_exit(&self, pending: PendingPlanExit) {
        *self.pending_plan_exit.write().await = Some(pending.clone());
        self.emit(RoderEvent::PolicyExitPlanRequested(
            PolicyExitPlanRequested {
                thread_id: pending.thread_id,
                turn_id: pending.turn_id,
                request_id: pending.request_id,
                target_mode: pending.target_mode,
                plan_summary: pending.plan_summary,
                next_steps: pending.next_steps,
                timestamp: OffsetDateTime::now_utc(),
            },
        ))
        .await;
    }

    pub async fn resolve_pending_plan_exit(
        &self,
        request_id: &str,
        approved: bool,
    ) -> anyhow::Result<Option<PendingPlanExit>> {
        let mut pending = self.pending_plan_exit.write().await;
        let Some(current) = pending.clone() else {
            return Ok(None);
        };
        if current.request_id != request_id {
            anyhow::bail!("pending plan exit request {request_id:?} was not found");
        }
        *pending = None;
        drop(pending);

        let approved = approved && !current.is_expired(OffsetDateTime::now_utc());
        let resolved_mode = if approved {
            let previous_mode = self
                .effective_policy_mode_for_thread(&current.thread_id)
                .await;
            if self.thread_policy_mode(&current.thread_id).await?.is_some() {
                self.set_thread_policy_mode(&current.thread_id, current.target_mode)
                    .await?;
            } else {
                self.config.write().await.policy_mode = current.target_mode;
                self.emit(RoderEvent::PolicyModeChanged(PolicyModeChanged {
                    thread_id: current.thread_id.clone(),
                    turn_id: Some(current.turn_id.clone()),
                    previous_mode,
                    new_mode: current.target_mode,
                    reason: Some("approved plan exit".to_string()),
                    timestamp: OffsetDateTime::now_utc(),
                }))
                .await;
                self.auto_resolve_pending_tool_approvals().await;
            }
            self.effective_policy_mode_for_thread(&current.thread_id)
                .await
        } else {
            self.effective_policy_mode_for_thread(&current.thread_id)
                .await
        };
        self.emit_plan_exit_resolved(&current, approved, resolved_mode)
            .await;
        Ok(Some(current))
    }

    pub async fn resolve_tool_approval(
        &self,
        approval_id: &str,
        approved: bool,
    ) -> anyhow::Result<bool> {
        let pending = self.pending_tool_approvals.lock().await.remove(approval_id);
        let Some(pending) = pending else {
            return Ok(false);
        };
        self.emit(RoderEvent::ApprovalResolved(ApprovalResolved {
            thread_id: pending.thread_id,
            turn_id: pending.turn_id,
            approval_id: approval_id.to_string(),
            tool_id: pending.tool_id,
            tool_name: pending.tool_name,
            approved,
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;
        let _ = pending.tx.send(approved);
        Ok(true)
    }

    /// Completes a pending host-executed tool call (`tools/resolve`). Returns false when the
    /// request id is unknown, already resolved, timed out, or cancelled by a turn interrupt.
    pub async fn resolve_external_tool_call(
        &self,
        request_id: &str,
        resolution: ExternalToolResolution,
    ) -> anyhow::Result<bool> {
        let mut calls = self.pending_external_tool_calls.lock().await;
        let Some(pending) = calls.get(request_id) else {
            return Ok(false);
        };
        self.emit_external_execution(RoderEvent::ExternalToolCallResolved(
            ExternalToolCallResolved {
                thread_id: pending.thread_id.clone(),
                turn_id: pending.turn_id.clone(),
                request_id: request_id.to_string(),
                tool_id: pending.tool_id.clone(),
                tool_name: pending.tool_name.clone(),
                outcome: ExternalToolCallOutcome::Resolved,
                is_error: resolution.is_error,
                timestamp: OffsetDateTime::now_utc(),
            },
        ))
        .await?;
        let Some(pending) = calls.remove(request_id) else {
            return Ok(false);
        };
        drop(calls);
        let _ = pending.tx.send(resolution);
        Ok(true)
    }

    /// Drops every pending external tool call for the turn and reports them as cancelled so an
    /// interrupt does not leak requests waiting on `tools/resolve`.
    pub(super) async fn cancel_pending_external_tool_calls_for_turn(&self, turn_id: &TurnId) {
        let cancelled = {
            let mut pending = self.pending_external_tool_calls.lock().await;
            let request_ids = pending
                .iter()
                .filter(|(_, call)| &call.turn_id == turn_id)
                .map(|(request_id, _)| request_id.clone())
                .collect::<Vec<_>>();
            request_ids
                .into_iter()
                .filter_map(|request_id| pending.remove(&request_id).map(|call| (request_id, call)))
                .collect::<Vec<_>>()
        };
        for (request_id, call) in cancelled {
            self.emit(RoderEvent::ExternalToolCallResolved(
                ExternalToolCallResolved {
                    thread_id: call.thread_id,
                    turn_id: call.turn_id,
                    request_id,
                    tool_id: call.tool_id,
                    tool_name: call.tool_name,
                    outcome: ExternalToolCallOutcome::Cancelled,
                    is_error: true,
                    timestamp: OffsetDateTime::now_utc(),
                },
            ))
            .await;
        }
    }

    pub async fn resolve_user_input(
        &self,
        request_id: &str,
        answers: serde_json::Value,
    ) -> anyhow::Result<bool> {
        let pending = self.pending_user_inputs.lock().await.remove(request_id);
        let Some(pending) = pending else {
            return Ok(false);
        };
        self.emit(RoderEvent::UserInputResolved(UserInputResolved {
            thread_id: pending.thread_id,
            turn_id: pending.turn_id,
            request_id: request_id.to_string(),
            answers: answers.clone(),
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;
        let _ = pending.tx.send(answers);
        Ok(true)
    }

    pub(super) async fn emit_plan_exit_resolved(
        &self,
        current: &PendingPlanExit,
        approved: bool,
        resolved_mode: PolicyMode,
    ) {
        self.emit(RoderEvent::PolicyExitPlanResolved(PolicyExitPlanResolved {
            thread_id: current.thread_id.clone(),
            turn_id: current.turn_id.clone(),
            request_id: current.request_id.clone(),
            approved,
            target_mode: current.target_mode,
            resolved_mode,
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;
    }
}
