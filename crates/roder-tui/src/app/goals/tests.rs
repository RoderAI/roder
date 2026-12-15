use super::*;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use roder_app_server::{AppServer, LocalAppClient};
use roder_core::Runtime;
use std::sync::Arc;

async fn paused_app() -> (TuiApp<LocalAppClient>, Arc<Runtime>) {
    let runtime = Arc::new(Runtime::fake().unwrap());
    runtime
        .thread_goal_set(
            &"thread-test".into(),
            roder_api::goals::ThreadGoalPatch {
                objective: Some("Original work".into()),
                status: Some(ThreadGoalStatus::Paused),
                token_budget: Some(Some(100)),
            },
        )
        .await
        .unwrap();
    let server = Arc::new(AppServer::new(runtime.clone()));
    let app =
        super::super::tests::test_app_with_client(LocalAppClient::new(server.clone()), server);
    (app, runtime)
}

#[tokio::test]
async fn terminal_editor_isolates_paste_cancel_and_save_from_the_draft() {
    use crossterm::event::Event;
    let (mut app, _) = paused_app().await;
    app.run_goal_slash_command("").await;
    app.composer.insert_str("unfinished prompt");
    let open = Event::Key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL));
    app.handle_input_event(open.clone()).await;
    app.handle_input_event(Event::Paste(" discarded".into()))
        .await;
    app.handle_input_event(Event::Key(KeyCode::Esc.into()))
        .await;
    assert!(app.goal_editor.is_none());
    app.handle_input_event(open).await;
    app.handle_input_event(Event::Paste("\nadditional work".into()))
        .await;
    app.handle_input_event(Event::Key(KeyCode::Enter.into()))
        .await;
    assert!(app.goal_editor.is_none());
    let goal = app.current_goal.as_ref().unwrap();
    assert_eq!(goal.objective, "Original work\nadditional work");
    assert_eq!(goal.status, ThreadGoalStatus::Paused);
    assert_eq!(goal.token_budget, Some(100));
    assert_eq!(app.native_view_state().composer, "unfinished prompt");
}

#[tokio::test]
async fn native_controls_preserve_draft_and_ignore_stale_actions() {
    use NativeGoalAction::*;
    let (mut app, _) = paused_app().await;
    app.run_goal_slash_command("").await;
    app.composer.insert_str("Unsent draft");
    let old = app.current_goal.clone().unwrap();
    app.apply_goal_action(&old, Edit("Revised\nwork".into()))
        .await;
    // Simulate an editor whose controller hasn't seen the server update yet.
    app.current_goal = Some(old.clone());
    app.apply_goal_action(&old, Clear).await;
    let goal = app.current_goal.clone().unwrap();
    assert_eq!(goal.objective, "Revised\nwork");
    assert_eq!(goal.token_budget, Some(100));
    assert_eq!(goal.status, ThreadGoalStatus::Paused);
    app.apply_goal_action(&goal, Resume).await;
    let active = app.current_goal.clone().unwrap();
    assert_eq!(active.status, ThreadGoalStatus::Active);
    app.apply_goal_action(&active, Pause).await;
    let paused = app.current_goal.clone().unwrap();
    assert_eq!(paused.status, ThreadGoalStatus::Paused);
    app.apply_goal_action(&paused, Clear).await;
    assert!(app.current_goal.is_none());
    assert_eq!(app.native_view_state().composer, "Unsent draft");
}

#[tokio::test]
async fn editing_paused_goal_preserves_status_and_budget() {
    let (mut app, runtime) = paused_app().await;
    app.run_goal_slash_command("edit Revised work").await;
    let goal = runtime
        .thread_goal_get(&app.thread_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(goal.objective, "Revised work");
    assert_eq!(goal.status, ThreadGoalStatus::Paused);
    assert_eq!(goal.token_budget, Some(100));
    let native = app.native_view_state().goal.unwrap();
    assert_eq!(native.objective, "Revised work");
    assert_eq!(native.status, ThreadGoalStatus::Paused);
    app.current_goal.as_mut().unwrap().thread_id = "other-thread".into();
    assert!(app.native_view_state().goal.is_none());
    app.current_goal = Some(native);
    app.run_goal_slash_command("clear").await;
    assert!(app.native_view_state().goal.is_none());
}

#[tokio::test]
async fn unfinished_replacement_asks_and_cancellation_preserves_goal() {
    let (mut app, runtime) = paused_app().await;
    app.run_goal_slash_command("Replacement work").await;
    assert!(matches!(
        app.confirm_dialog.as_ref().map(|state| &state.dialog),
        Some(ConfirmDialog::ReplaceGoal { .. })
    ));
    app.handle_confirm_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), false)
        .await;
    assert!(app.confirm_dialog.is_none());
    assert_eq!(
        runtime
            .thread_goal_get(&app.thread_id)
            .await
            .unwrap()
            .unwrap()
            .objective,
        "Original work"
    );
}

#[tokio::test]
async fn invalid_replacement_does_not_clear_existing_goal() {
    let (mut app, runtime) = paused_app().await;
    app.run_goal_slash_command(&"x".repeat(4001)).await;
    app.handle_confirm_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE), false)
        .await;
    assert_eq!(
        runtime
            .thread_goal_get(&app.thread_id)
            .await
            .unwrap()
            .unwrap()
            .objective,
        "Original work"
    );
}

#[test]
fn edits_preserve_stopped_status_except_completed_or_budget_limited() {
    for status in [
        ThreadGoalStatus::Active,
        ThreadGoalStatus::Paused,
        ThreadGoalStatus::Blocked,
        ThreadGoalStatus::UsageLimited,
    ] {
        assert_eq!(edited_goal_status(status), status);
    }
    assert_eq!(
        edited_goal_status(ThreadGoalStatus::Complete),
        ThreadGoalStatus::Active
    );
    assert_eq!(
        edited_goal_status(ThreadGoalStatus::BudgetLimited),
        ThreadGoalStatus::Active
    );
}
