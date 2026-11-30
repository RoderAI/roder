use super::turn_driver::TurnState;
use super::*;

pub(super) enum TimeoutHandling {
    ContinueRound,
    StopTurn,
}

pub(super) enum RoundStartAction {
    Proceed,
    ContinueNextRound,
    StopTurn,
}

impl Runtime {
    pub(super) async fn check_round_start(
        &self,
        state: &mut TurnState,
        steering: &mut tokio::sync::watch::Receiver<u64>,
    ) -> anyhow::Result<RoundStartAction> {
        if let Some(deadline) = state.turn_deadline
            && deadline_expired(deadline)
        {
            self.fail_turn_due_to_deadline(
                &state.req.thread_id,
                &state.turn_id,
                deadline,
                &state.transcript,
            )
            .await?;
            return Ok(RoundStartAction::StopTurn);
        }
        let steers = self.drain_turn_steers(&state.turn_id, steering).await;
        self.append_steers(&state.req, &state.turn_id, &mut state.transcript, steers)
            .await?;

        if state.runtime_profile == RuntimeProfile::Eval
            && let Some(remaining) = crate::deadline_policy::should_start_finalization(
                state.turn_deadline,
                state.deadline_finalization_reserve,
                state.deadline_finalization_requested
                    || state.deadline_scoreable_completion_requested,
            )
        {
            if state.req.task_ledger_required
                && state.task_ledger_completion_reminders < TASK_LEDGER_COMPLETION_REMINDER_LIMIT
                && let Some(prompt) = task_ledger_completion_prompt(&state.transcript)
            {
                state.task_ledger_completion_reminders += 1;
                state.deadline_scoreable_completion_requested = true;
                let item = TranscriptItem::UserMessage(UserMessage::text(
                    task_ledger_deadline_completion_prompt(
                        remaining,
                        state.deadline_finalization_reserve,
                        &prompt,
                    ),
                ));
                self.persist_turn_item(&state.req.thread_id, &state.turn_id, &item)
                    .await?;
                state.transcript.push(item);
                return Ok(RoundStartAction::ContinueNextRound);
            }
            self.start_deadline_finalization(
                &state.req.thread_id,
                &state.turn_id,
                &mut state.transcript,
                remaining,
            )
            .await?;
            state.deadline_finalization_requested = true;
        }

        if state.runtime_profile == RuntimeProfile::Eval
            && state.req.task_ledger_required
            && !state.deadline_finalization_requested
            && state.task_ledger_scoreable_checkpoints < TASK_LEDGER_SCOREABLE_CHECKPOINT_LIMIT
            && let Some(remaining) = deadline_remaining_seconds(state.turn_deadline)
            && remaining <= TASK_LEDGER_SCOREABLE_CHECKPOINT_SECONDS
            && remaining > state.deadline_finalization_reserve
            && let Some(prompt) = task_ledger_completion_prompt(&state.transcript)
        {
            state.task_ledger_scoreable_checkpoints += 1;
            let item = TranscriptItem::UserMessage(UserMessage::text(
                task_ledger_scoreable_checkpoint_prompt(remaining, &prompt),
            ));
            self.persist_turn_item(&state.req.thread_id, &state.turn_id, &item)
                .await?;
            state.transcript.push(item);
            return Ok(RoundStartAction::ContinueNextRound);
        }

        Ok(RoundStartAction::Proceed)
    }
    pub(super) async fn fail_turn_with_error(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        message: String,
    ) -> anyhow::Result<()> {
        self.persist_turn_item(
            thread_id,
            turn_id,
            &TranscriptItem::Error(ErrorRecord {
                message: message.clone(),
            }),
        )
        .await?;
        self.emit(RoderEvent::TurnFailed(TurnFailed {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            error: message.clone(),
            error_kind: None,
            usage: None,
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;
        self.complete_team_member_turn_with_result(
            thread_id,
            turn_id,
            TeamMemberStatus::Failed,
            None,
            Some(message),
        )
        .await?;
        Ok(())
    }

    pub(super) async fn fail_turn_due_to_deadline(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        deadline: OffsetDateTime,
        transcript: &[TranscriptItem],
    ) -> anyhow::Result<()> {
        let partial_result = turn_partial_result(transcript);
        self.emit(RoderEvent::TurnPartialResult(TurnPartialResult {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            summary: partial_result.clone(),
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;
        self.emit(RoderEvent::TurnDeadlineExceeded(TurnDeadlineExceeded {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            deadline,
            partial_result: partial_result.clone(),
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;
        let message = "turn deadline expired".to_string();
        let detailed_message = format!("{message}: {partial_result}");
        self.persist_turn_item(
            thread_id,
            turn_id,
            &TranscriptItem::Error(ErrorRecord {
                message: detailed_message.clone(),
            }),
        )
        .await?;
        self.emit(RoderEvent::TurnFailed(TurnFailed {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            error: message,
            error_kind: Some("deadline_timeout".to_string()),
            usage: None,
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;
        self.complete_team_member_turn_with_result(
            thread_id,
            turn_id,
            TeamMemberStatus::Failed,
            None,
            Some(detailed_message),
        )
        .await?;
        Ok(())
    }

    pub(super) async fn start_deadline_finalization(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        transcript: &mut Vec<TranscriptItem>,
        remaining_seconds: u64,
    ) -> anyhow::Result<()> {
        let item = TranscriptItem::UserMessage(crate::deadline_policy::finalization_message(
            remaining_seconds,
        ));
        self.persist_turn_item(thread_id, turn_id, &item).await?;
        transcript.push(item);
        self.emit(RoderEvent::TurnPartialResult(TurnPartialResult {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            summary: turn_partial_result(transcript),
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;
        Ok(())
    }

    /// Unified handler for an inference timeout fired either while opening the
    /// stream or while awaiting the next stream event.
    pub(super) async fn handle_inference_timeout(
        &self,
        state: &mut TurnState,
        deadline: OffsetDateTime,
        timeout_action: InferenceTimeoutAction,
    ) -> anyhow::Result<TimeoutHandling> {
        if state.runtime_profile == RuntimeProfile::Eval && !state.deadline_finalization_requested {
            let remaining = deadline_remaining_seconds(state.turn_deadline).unwrap_or(0);
            if timeout_action == InferenceTimeoutAction::ScoreableCheckpoint
                && state.task_ledger_scoreable_checkpoints < TASK_LEDGER_SCOREABLE_CHECKPOINT_LIMIT
                && let Some(prompt) = task_ledger_completion_prompt(&state.transcript)
            {
                state.task_ledger_scoreable_checkpoints += 1;
                let item = TranscriptItem::UserMessage(UserMessage::text(
                    task_ledger_scoreable_checkpoint_prompt(remaining, &prompt),
                ));
                self.persist_turn_item(&state.req.thread_id, &state.turn_id, &item)
                    .await?;
                state.transcript.push(item);
                return Ok(TimeoutHandling::ContinueRound);
            }
            self.start_deadline_finalization(
                &state.req.thread_id,
                &state.turn_id,
                &mut state.transcript,
                remaining,
            )
            .await?;
            state.deadline_finalization_requested = true;
            return Ok(TimeoutHandling::ContinueRound);
        }
        self.fail_turn_due_to_deadline(
            &state.req.thread_id,
            &state.turn_id,
            deadline,
            &state.transcript,
        )
        .await?;
        Ok(TimeoutHandling::StopTurn)
    }

    /// Emits the reliability-limit event for a continuation (loop persistence)
    /// without failing the turn.
    pub(super) async fn record_reliability_limit_continuation(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        provider: &str,
        model: &str,
        limit: ReliabilityLimitHit,
    ) {
        self.emit(RoderEvent::ReliabilityLimitRecorded(
            ReliabilityLimitRecorded {
                context: ReliabilityContext {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    tool_id: None,
                    tool_name: None,
                    provider: Some(provider.to_string()),
                    model: Some(model.to_string()),
                },
                error_class: limit.error_class,
                limit_kind: limit.limit_kind,
                decision: limit.decision,
                current: limit.current,
                limit: limit.limit,
                details: ReliabilityDetails::redacted(&limit.message),
                timestamp: OffsetDateTime::now_utc(),
            },
        ))
        .await;
    }

    pub(super) async fn fail_turn_due_to_reliability_limit(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        provider: &str,
        model: &str,
        limit: ReliabilityLimitHit,
        transcript: &[TranscriptItem],
    ) -> anyhow::Result<()> {
        self.emit(RoderEvent::ReliabilityLimitRecorded(
            ReliabilityLimitRecorded {
                context: ReliabilityContext {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    tool_id: None,
                    tool_name: None,
                    provider: Some(provider.to_string()),
                    model: Some(model.to_string()),
                },
                error_class: limit.error_class,
                limit_kind: limit.limit_kind,
                decision: limit.decision,
                current: limit.current,
                limit: limit.limit,
                details: ReliabilityDetails::redacted(&limit.message),
                timestamp: OffsetDateTime::now_utc(),
            },
        ))
        .await;
        let partial_result = turn_partial_result(transcript);
        self.emit(RoderEvent::TurnPartialResult(TurnPartialResult {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            summary: partial_result.clone(),
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;
        let message = format!("reliability limit reached: {}", limit.message);
        let detailed_message = format!("{message}: {partial_result}");
        self.persist_turn_item(
            thread_id,
            turn_id,
            &TranscriptItem::Error(ErrorRecord {
                message: detailed_message.clone(),
            }),
        )
        .await?;
        self.emit(RoderEvent::TurnFailed(TurnFailed {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            error: message,
            error_kind: Some("reliability_limit".to_string()),
            usage: None,
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;
        self.complete_team_member_turn_with_result(
            thread_id,
            turn_id,
            TeamMemberStatus::Failed,
            None,
            Some(detailed_message),
        )
        .await?;
        Ok(())
    }
}

pub(super) fn transcript_has_images(transcript: &[TranscriptItem]) -> bool {
    transcript.iter().any(|item| {
        matches!(
            item,
            TranscriptItem::UserMessage(message) if !message.images.is_empty()
        )
    })
}

pub(super) fn transcript_has_task_ledger(transcript: &[TranscriptItem]) -> bool {
    transcript.iter().any(|item| {
        matches!(
            item,
            TranscriptItem::ToolResult(result)
                if result.name.as_deref() == Some(TASK_LEDGER_TOOL_NAME) && !result.is_error
        )
    })
}

pub(super) fn task_ledger_completion_prompt(transcript: &[TranscriptItem]) -> Option<String> {
    let latest = transcript.iter().rev().find_map(|item| match item {
        TranscriptItem::ToolResult(result)
            if result.name.as_deref() == Some(TASK_LEDGER_TOOL_NAME) && !result.is_error =>
        {
            Some(result.result.as_str())
        }
        _ => None,
    })?;
    if !task_ledger_has_open_items(latest) {
        return None;
    }

    let mut ledger = latest.chars().take(1500).collect::<String>();
    if latest.chars().nth(1500).is_some() {
        ledger.push_str("...");
    }
    Some(format!(
        "Task Ledger Completion Required: the latest task ledger still has pending or in-progress items. Do not provide a final answer yet. Use tools to complete the remaining scoreable work, create or update any required output files, then call `{TASK_LEDGER_TOOL_NAME}` with every task completed and evidence before finalizing.\n\nLatest ledger:\n{ledger}"
    ))
}

pub(super) fn task_ledger_deadline_completion_prompt(
    remaining_seconds: u64,
    reserve_seconds: u64,
    completion_prompt: &str,
) -> String {
    format!(
        "Eval deadline scoreable completion: {remaining_seconds} seconds remain in the {reserve_seconds}-second finalization reserve. Do not browse, search, or start slow work. Use the available tools now to create or update the required scoreable output files, run only a quick local check if needed, then update the task ledger to completed before finalizing.\n\n{completion_prompt}"
    )
}

pub(super) fn task_ledger_scoreable_checkpoint_prompt(
    remaining_seconds: u64,
    completion_prompt: &str,
) -> String {
    format!(
        "Scoreable Output Checkpoint: {remaining_seconds} seconds remain before the eval deadline. Before any further research, browsing, or long commands, use tools now to ensure the required output file(s) exist with the best evidence-backed answer, even if provisional. If a scoreable file already exists, read it and preserve that candidate unless you have stronger task-specific evidence for a replacement. Do not overwrite a plausible dated, historical, or local-evidence candidate with a current live-page, partial-coverage, or weaker guess merely to refresh the checkpoint. You may continue refining afterward, but do not apologize or finalize until the scoreable file exists and the task ledger is updated.\n\n{completion_prompt}"
    )
}

fn task_ledger_has_open_items(ledger: &str) -> bool {
    ledger.lines().any(|line| {
        let line = line.trim_start();
        line.starts_with("- pending:") || line.starts_with("- in_progress:")
    })
}

pub(super) fn turn_deadline_for_config(cfg: &RuntimeConfig) -> Option<OffsetDateTime> {
    cfg.turn_deadline_seconds
        .filter(|seconds| *seconds > 0)
        .map(|seconds| OffsetDateTime::now_utc() + Duration::seconds(seconds as i64))
}

pub(super) fn deadline_expired(deadline: OffsetDateTime) -> bool {
    OffsetDateTime::now_utc() >= deadline
}

pub(crate) fn deadline_remaining_seconds(deadline: Option<OffsetDateTime>) -> Option<u64> {
    let deadline = deadline?;
    let now = OffsetDateTime::now_utc();
    if deadline <= now {
        return Some(0);
    }
    Some((deadline - now).unsigned_abs().as_secs().max(1))
}

pub(super) fn deadline_instant(deadline: OffsetDateTime) -> tokio::time::Instant {
    let now = OffsetDateTime::now_utc();
    if deadline <= now {
        return tokio::time::Instant::now();
    }
    tokio::time::Instant::now() + (deadline - now).unsigned_abs()
}

pub(super) fn inference_timeout_deadline(
    deadline: Option<OffsetDateTime>,
    runtime_profile: RuntimeProfile,
    task_ledger_required: bool,
    reserve_seconds: u64,
    finalization_requested: bool,
    task_ledger_scoreable_checkpoints: u8,
    transcript: &[TranscriptItem],
) -> Option<(OffsetDateTime, InferenceTimeoutAction)> {
    let deadline = deadline?;
    if runtime_profile == RuntimeProfile::Eval
        && task_ledger_required
        && !finalization_requested
        && task_ledger_scoreable_checkpoints < TASK_LEDGER_SCOREABLE_CHECKPOINT_LIMIT
        && TASK_LEDGER_SCOREABLE_CHECKPOINT_SECONDS > reserve_seconds
        && task_ledger_completion_prompt(transcript).is_some()
    {
        let checkpoint_deadline =
            deadline - Duration::seconds(TASK_LEDGER_SCOREABLE_CHECKPOINT_SECONDS as i64);
        if checkpoint_deadline > OffsetDateTime::now_utc() {
            return Some((
                checkpoint_deadline,
                InferenceTimeoutAction::ScoreableCheckpoint,
            ));
        }
    }
    if runtime_profile == RuntimeProfile::Eval && !finalization_requested {
        return Some((
            deadline - Duration::seconds(reserve_seconds as i64),
            InferenceTimeoutAction::Finalization,
        ));
    }
    Some((deadline, InferenceTimeoutAction::Finalization))
}

pub(super) fn turn_partial_result(transcript: &[TranscriptItem]) -> String {
    let tool_results = transcript
        .iter()
        .filter(|item| matches!(item, TranscriptItem::ToolResult(_)))
        .count();
    let assistant_messages = transcript
        .iter()
        .filter(|item| matches!(item, TranscriptItem::AssistantMessage(_)))
        .count();
    format!(
        "partial turn state: {} transcript items, {assistant_messages} assistant messages, {tool_results} tool results",
        transcript.len()
    )
}
