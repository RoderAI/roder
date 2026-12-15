use super::*;
use crate::app::tests::{sample_user_input_questions, test_app, test_thread_with_items};
use roder_api::events::{
    ApprovalRequested, ApprovalResolved, InferenceEventReceived, TurnCompleted, TurnFailed,
    TurnInterrupted, TurnStarted, UserInputRequested, UserInputResolved,
};
use roder_api::inference::{InferenceEvent, ReasoningDelta};
use roder_api::lifecycle::{TurnCleanupState, TurnLifecycleRecord, TurnLifecycleState};
use roder_protocol::Item;
use time::OffsetDateTime;

#[tokio::test]
async fn auth_failure_holds_followups_until_explicit_retry() {
    use crate::app::tests::{RecordingClient, rendered_timeline_text, test_app_with_client};

    let client = RecordingClient::new();
    let mut app = test_app_with_client(
        client.clone(),
        Arc::new(AppServer::new(Arc::new(
            roder_core::Runtime::fake().unwrap(),
        ))),
    );
    app.active_turn_id = Some("expired".into());
    app.provider = "codex".into();
    app.last_user_prompt = Some(PendingPrompt::with_images("task", "original", vec![]));
    app.queue_prepared_prompt(PendingPrompt::with_images("later", "later", vec![]));
    app.handle_server_event(
        RoderEvent::TurnFailed(TurnFailed {
            thread_id: app.thread_id.clone(),
            turn_id: "expired".into(),
            error_kind: Some("authentication".into()),
            error: "sensitive-provider-detail".into(),
            usage: None,
            timestamp: OffsetDateTime::now_utc(),
        }),
        Instant::now(),
    )
    .await;
    let text = rendered_timeline_text(&mut app);
    assert!(text.contains("/auth") && text.contains("/retry") && text.contains("/model"));
    assert!(!text.contains("sensitive-provider-detail"));
    assert!(!app.submit_next_queued_prompt().await);
    assert!(client.requests.lock().unwrap().is_empty());
    app.run_slash_command_invocation("auth".into(), String::new())
        .await;
    assert_eq!(client.next_request().await.method, "auth/codex/login");
    assert!(!app.submit_next_queued_prompt().await);
    client.requests.lock().unwrap().clear();
    app.run_slash_command_invocation("retry".into(), String::new())
        .await;
    let retry = client.next_request().await;
    assert_eq!(retry.method, "turn/start");
    assert!(retry.params.unwrap().to_string().contains("original"));
    assert_eq!(app.queued_prompt_count(), 1);
}

#[tokio::test]
async fn auth_recovery_respects_typed_errors_and_external_logins() {
    let mut app = test_app();
    let expired = "Failed to authenticate. OAuth access token has expired.";
    assert!(TuiApp::<LocalAppClient>::provider_auth_failed(
        None, expired
    ));
    assert!(!TuiApp::<LocalAppClient>::provider_auth_failed(
        Some("rate_limit"),
        expired
    ));
    assert!(!TuiApp::<LocalAppClient>::provider_auth_failed(
        None,
        "Failed to authenticate to GitHub"
    ));
    app.agent_backend = AgentBackendChoice::ClaudeCode;
    app.run_auth_slash_command("").await;
    assert!(crate::app::tests::rendered_timeline_text(&mut app).contains("claude auth login"));
    assert!(app.native_models.login.is_none());
}

fn assert_status(app: &TuiApp<impl AppClient>, label: &str, running: bool) {
    let frame = app.native_view_state();
    assert_eq!(frame.status, label);
    assert_eq!(frame.status_running, running);
}

#[tokio::test]
async fn only_active_turn_headings_reach_the_native_status() {
    let mut app = test_app();
    let thread_id = app.thread_id.clone();
    let now = Instant::now();
    let timestamp = OffsetDateTime::now_utc();
    let delta = |turn: &str, text: &str| {
        RoderEvent::InferenceEventReceived(InferenceEventReceived {
            thread_id: thread_id.clone(),
            turn_id: turn.into(),
            event: InferenceEvent::ReasoningDelta(ReasoningDelta { text: text.into() }),
            timestamp,
        })
    };
    app.active_turn_id = Some("live".into());
    app.progress.set(TerminalProgress::Working);
    for text in [
        "Unlabelled text ",
        "**inline emphasis**",
        "\n*",
        "*Checking ",
        "paths*",
    ] {
        app.handle_server_event(delta("live", text), now).await;
        assert_status(&app, "Thinking", true);
    }
    app.handle_server_event(delta("live", "*\n\nMore text."), now)
        .await;
    assert_status(&app, "Checking paths", true);
    assert!(app.native_view_state().messages.is_empty());
    app.handle_server_event(delta("old", "**Stale heading**"), now)
        .await;
    assert_status(&app, "Checking paths", true);
    app.handle_server_event(delta("live", "\n**Running tests**"), now)
        .await;
    assert_status(&app, "Running tests", true);
    app.handle_server_event(
        RoderEvent::TurnInterrupted(TurnInterrupted {
            thread_id: thread_id.clone(),
            turn_id: "live".into(),
            usage: None,
            timestamp,
        }),
        now,
    )
    .await;
    assert_status(&app, "Ready", false);
    assert_eq!(app.native_view_state().last_completed_turn, None);
    app.active_turn_id = Some("next".into());
    assert_status(&app, "Thinking", true);
}

#[test]
fn summary_status_only_reads_explicit_public_summary_blocks() {
    let mut app = test_app();
    app.active_turn_id = Some("current".into());
    let item = |blocks: serde_json::Value| {
        InferenceEvent::OutputItemCompleted(serde_json::json!({
            "type": "reasoning",
            "content": [{"type": "reasoning_text", "text": "Private body"}],
            "summary": blocks,
        }))
    };
    app.working_status
        .observe(&item(serde_json::json!([])), app.agent_backend);
    assert_status(&app, "Thinking", true);
    app.working_status.observe(
        &item(serde_json::json!([
            {"type": "summary_text", "text": "Reading the manifest\nMore details."},
            {"type": "reasoning_text", "text": "Not a summary"}
        ])),
        app.agent_backend,
    );
    assert_status(&app, "Reading the manifest", true);
    app.working_status.observe(
        &InferenceEvent::ProviderMetadata(
            serde_json::json!({"claude_code_working_status":"Indexing files"}),
        ),
        AgentBackendChoice::ClaudeCode,
    );
    assert_status(&app, "Indexing files", true);
}

#[test]
fn paused_failed_and_recovery_states_stop_the_sheen() {
    let mut app = test_app();
    app.active_turn_id = Some("active".into());
    app.working_status.push_delta("**Checking files**");
    app.progress
        .set(TerminalProgress::Paused(WaitKind::Permission));
    assert_status(&app, "Awaiting approval", false);
    app.progress
        .set(TerminalProgress::Paused(WaitKind::Question));
    assert_status(&app, "Awaiting answer", false);
    app.progress.set(TerminalProgress::Working);
    app.compaction_active = true;
    assert_status(&app, "Compacting context", true);
    app.working_status.lifecycle(&TurnLifecycleRecord::new(
        app.thread_id.clone(),
        "active".into(),
        TurnLifecycleState::InterruptRequested,
        TurnCleanupState::TimedOut,
        None,
        OffsetDateTime::now_utc(),
    ));
    assert_status(&app, "Cleanup timed out — recovery needed", false);
    app.progress.set(TerminalProgress::Error);
    assert_status(&app, "Turn failed", false);
}

#[test]
fn resuming_a_turn_clears_stale_status_and_selects_its_own_summary() {
    let mut app = test_app();
    app.compaction_active = true;
    app.working_status.push_delta("**Previous thread**");
    let mut thread = test_thread_with_items(
        "resumed",
        vec![Item::Reasoning {
            id: "item".into(),
            summary: vec!["**Reviewing changes**\n\nMore details".into()],
            content: vec!["Other content".into()],
            status: None,
        }],
    );
    thread.status.active_turn_id = Some("turn-resumed".into());
    app.apply_thread(thread.clone());
    assert_status(&app, "Reviewing changes", true);
    assert!(app.native_view_state().messages.is_empty());
    thread.status.active_turn_id = Some("another-turn".into());
    app.apply_thread(thread.clone());
    assert_status(&app, "Thinking", true);
    thread.status.active_turn_id = None;
    app.apply_thread(thread);
    assert_status(&app, "Ready", false);
    assert!(app.native_view_state().messages.is_empty());
}

#[tokio::test]
async fn native_attention_tracks_pending_requests_across_resume_without_flagging_local_dialogs() {
    let mut app = test_app();
    let thread_id = app.thread_id.clone();
    let mut thread = test_thread_with_items(&thread_id, vec![]);
    thread.status.active_turn_id = Some("current".into());
    app.apply_thread(thread.clone());
    app.confirm_dialog = Some(ConfirmDialogState::new(ConfirmDialog::Exit));
    assert_eq!(app.native_view_state().attention, None);

    let timestamp = OffsetDateTime::now_utc();
    let now = Instant::now();
    app.handle_server_event(
        RoderEvent::ApprovalRequested(ApprovalRequested {
            thread_id: thread_id.clone(),
            turn_id: "current".into(),
            approval_id: "approval".into(),
            tool_id: "tool".into(),
            tool_name: "edit".into(),
            reason: None,
            timestamp,
        }),
        now,
    )
    .await;
    app.apply_thread(thread.clone());
    assert_eq!(
        app.native_view_state().attention,
        Some(NativeAttention::Approval)
    );
    assert_status(&app, "Awaiting approval", false);
    assert_eq!(
        app.active_turn_timer
            .elapsed(Instant::now() + Duration::from_secs(30)),
        Duration::ZERO
    );
    app.handle_server_event(
        RoderEvent::UserInputRequested(UserInputRequested {
            thread_id: thread_id.clone(),
            turn_id: "current".into(),
            request_id: "question".into(),
            questions: sample_user_input_questions(),
            timestamp,
        }),
        now,
    )
    .await;
    app.apply_thread(thread);
    assert_eq!(
        app.native_view_state().attention,
        Some(NativeAttention::Question)
    );
    assert_status(&app, "Awaiting answer", false);
    let answered = Instant::now() + Duration::from_secs(30);
    assert_eq!(app.active_turn_timer.elapsed(answered), Duration::ZERO);
    app.handle_server_event(
        RoderEvent::UserInputResolved(UserInputResolved {
            thread_id: thread_id.clone(),
            turn_id: "current".into(),
            request_id: "question".into(),
            answers: serde_json::json!({}),
            timestamp,
        }),
        answered,
    )
    .await;
    assert_eq!(
        app.native_view_state().attention,
        Some(NativeAttention::Approval)
    );
    let approved = answered + Duration::from_secs(30);
    assert_eq!(app.active_turn_timer.elapsed(approved), Duration::ZERO);
    app.handle_server_event(
        RoderEvent::ApprovalResolved(ApprovalResolved {
            thread_id,
            turn_id: "current".into(),
            approval_id: "approval".into(),
            tool_id: "tool".into(),
            tool_name: "edit".into(),
            approved: true,
            timestamp,
        }),
        approved,
    )
    .await;
    assert_eq!(app.native_view_state().attention, None);
    assert_status(&app, "Thinking", true);
    assert_eq!(
        app.active_turn_timer
            .elapsed(approved + Duration::from_secs(5)),
        Duration::from_secs(5)
    );
}

#[test]
fn resuming_ignores_waits_from_other_turns_when_timing_active_work() {
    let mut app = test_app();
    let mut thread = test_thread_with_items(&app.thread_id, vec![]);
    thread.status.active_turn_id = Some("current".into());
    app.confirm_dialog = Some(ConfirmDialogState::new(ConfirmDialog::ToolApproval {
        turn_id: "delegated".into(),
        approval_id: "approval".into(),
        tool_name: "edit".into(),
        reason: None,
    }));
    app.user_input_dialog = UserInputDialogState::from_event(
        "question".into(),
        "current".into(),
        &sample_user_input_questions(),
    );
    app.apply_thread(thread.clone());
    assert_eq!(
        app.progress.desired(),
        TerminalProgress::Paused(WaitKind::Question)
    );
    assert_eq!(
        app.active_turn_timer
            .elapsed(Instant::now() + Duration::from_secs(30)),
        Duration::ZERO
    );

    thread.status.active_turn_id = Some("next".into());
    app.apply_thread(thread);
    assert_eq!(app.progress.desired(), TerminalProgress::Working);
    let now = Instant::now();
    let elapsed = app.active_turn_timer.elapsed(now);
    assert_eq!(
        app.active_turn_timer.elapsed(now + Duration::from_secs(5)),
        elapsed + Duration::from_secs(5)
    );
}

#[tokio::test]
async fn interrupted_approval_does_not_leave_a_request_or_unread_completion() {
    let mut app = test_app();
    app.active_turn_id = Some("waiting".into());
    app.confirm_dialog = Some(ConfirmDialogState::new(ConfirmDialog::ToolApproval {
        turn_id: "waiting".into(),
        approval_id: "approval".into(),
        tool_name: "edit".into(),
        reason: None,
    }));
    app.clear_prompts_for_turn("unrelated");
    assert_eq!(
        app.native_view_state().attention,
        Some(NativeAttention::Approval)
    );
    app.handle_server_event(
        RoderEvent::TurnInterrupted(TurnInterrupted {
            thread_id: app.thread_id.clone(),
            turn_id: "waiting".into(),
            usage: None,
            timestamp: OffsetDateTime::now_utc(),
        }),
        Instant::now(),
    )
    .await;
    let frame = app.native_view_state();
    assert_eq!(frame.attention, None);
    assert_eq!(frame.last_completed_turn, None);
    assert!(frame.panel.is_none());
}

#[tokio::test]
async fn completion_survives_coalesced_next_turn_and_failure_but_is_scoped_to_the_session() {
    let mut app = test_app();
    let thread_id = app.thread_id.clone();
    let now = Instant::now();
    let timestamp = OffsetDateTime::now_utc();
    app.active_turn_id = Some("success".into());
    app.handle_server_event(
        RoderEvent::TurnCompleted(TurnCompleted {
            thread_id: thread_id.clone(),
            turn_id: "success".into(),
            usage: None,
            finish_reason: None,
            timestamp,
        }),
        now,
    )
    .await;
    app.handle_server_event(
        RoderEvent::TurnStarted(TurnStarted {
            thread_id: thread_id.clone(),
            turn_id: "next".into(),
            runtime_profile: Default::default(),
            timestamp,
        }),
        now,
    )
    .await;
    let frame = app.native_view_state();
    assert_eq!(frame.active_turn.as_deref(), Some("next"));
    assert_eq!(frame.last_completed_turn.as_deref(), Some("success"));
    app.handle_server_event(
        RoderEvent::TurnFailed(TurnFailed {
            thread_id,
            turn_id: "next".into(),
            error: "failed".into(),
            error_kind: None,
            usage: None,
            timestamp,
        }),
        now,
    )
    .await;
    assert_eq!(
        app.native_view_state().last_completed_turn.as_deref(),
        Some("success")
    );

    let mut other = test_thread_with_items("other", vec![]);
    other.status.active_turn_id = Some("turn-other".into());
    app.apply_thread(other);
    assert_eq!(app.native_view_state().last_completed_turn, None);
    app.apply_thread(test_thread_with_items("saved", vec![]));
    assert_eq!(
        app.native_view_state().last_completed_turn.as_deref(),
        Some("turn-saved")
    );
}
