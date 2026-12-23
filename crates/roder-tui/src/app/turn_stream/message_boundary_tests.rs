use super::*;
use crate::app::tests::{rendered_timeline_text, test_app};
use roder_api::events::InferenceEventReceived;
use roder_api::inference::{InferenceEvent, MessageDelta};
use time::OffsetDateTime;

const FIRST: &str = "I'll load the workspace tools.";
const SECOND: &str = "Surveying both repos.";

async fn send(app: &mut TuiApp<LocalAppClient>, event: InferenceEvent) {
    let event = RoderEvent::InferenceEventReceived(InferenceEventReceived {
        thread_id: app.thread_id.clone(),
        turn_id: "live".into(),
        event,
        timestamp: OffsetDateTime::now_utc(),
    });
    app.handle_server_event(event, Instant::now()).await;
}

fn delta(text: &str) -> InferenceEvent {
    InferenceEvent::MessageDelta(MessageDelta {
        text: text.into(),
        phase: None,
    })
}

fn completed(kind: &str) -> InferenceEvent {
    InferenceEvent::OutputItemCompleted(serde_json::json!({ "type": kind }))
}

fn rows(app: &mut TuiApp<LocalAppClient>) -> Vec<String> {
    app.timeline.flush_streaming_animation();
    rendered_timeline_text(app)
        .trim_end()
        .lines()
        .map(|line| line.trim().to_owned())
        .collect()
}

/// Claude Code's `ToolSearch` has no row, so nothing visible separates the text
/// before it from the text after it.
#[tokio::test]
async fn messages_around_a_hidden_tool_call_stay_separate() {
    let mut app = test_app();
    app.active_turn_id = Some("live".into());
    send(&mut app, delta(FIRST)).await;
    send(&mut app, completed("message")).await;
    send(&mut app, delta("Surveying ")).await;
    send(&mut app, delta("both repos.")).await;

    let rows = rows(&mut app);
    let first = rows.iter().position(|row| row == FIRST);
    let second = rows.iter().position(|row| row == SECOND);
    let (Some(first), Some(second)) = (first, second) else {
        panic!("messages were joined: {rows:#?}");
    };
    assert_eq!(second, first + 2, "expected one blank row: {rows:#?}");
    assert!(rows[first + 1].is_empty(), "{rows:#?}");
}

#[tokio::test]
async fn other_completed_items_do_not_split_a_message() {
    let mut app = test_app();
    app.active_turn_id = Some("live".into());
    send(&mut app, delta("Surveying ")).await;
    send(&mut app, completed("reasoning")).await;
    send(&mut app, delta("both repos.")).await;

    let rows = rows(&mut app);
    assert!(rows.iter().any(|row| row == SECOND), "{rows:#?}");
}
