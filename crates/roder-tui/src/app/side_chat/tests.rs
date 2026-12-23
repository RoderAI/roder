use super::*;
use crate::app::tests::{RecordingClient, rendered_timeline_text, test_app_with_client};
use ratatui::{Terminal, backend::TestBackend};
use roder_api::events::{
    ApprovalRequested, EventEnvelope, InferenceEventReceived, TurnCompleted, TurnStarted,
};
use roder_api::inference::{InferenceEvent, MessageDelta};
use time::OffsetDateTime;

type App = TuiApp<RecordingClient>;

fn app() -> (App, RecordingClient) {
    let client = RecordingClient::new();
    let app = test_app_with_client(
        client.clone(),
        Arc::new(AppServer::new(Arc::new(
            roder_core::Runtime::fake().unwrap(),
        ))),
    );
    (app, client)
}

fn methods(client: &RecordingClient) -> Vec<String> {
    let requests = client.requests.lock().unwrap();
    requests.iter().map(|r| r.method.clone()).collect()
}

/// Drive requests until the side chat has nothing left to send.
async fn settle(app: &mut App) {
    for _ in 0..1000 {
        app.poll_side_chat().await;
        if app
            .side_chat
            .open
            .as_ref()
            .is_none_or(|chat| chat.request.is_none())
        {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("side chat never settled");
}

async fn press(app: &mut App, code: KeyCode) {
    app.handle_input_event(Event::Key(KeyEvent::from(code)))
        .await;
}

async fn deliver(app: &mut App, client: &RecordingClient, event: RoderEvent) {
    let mut events = client.events.subscribe();
    client
        .events
        .send(EventEnvelope {
            event_id: "event".into(),
            seq: 1,
            timestamp: OffsetDateTime::UNIX_EPOCH,
            source: event.source(),
            kind: event.kind().into(),
            thread_id: event.thread_id().cloned(),
            turn_id: None,
            event,
        })
        .unwrap();
    app.drain_server_events(&mut events, &SystemClock, None)
        .await;
}

fn text(message: &str) -> RoderEvent {
    RoderEvent::InferenceEventReceived(InferenceEventReceived {
        thread_id: "side-1".into(),
        turn_id: "side-turn".into(),
        event: InferenceEvent::MessageDelta(MessageDelta {
            text: message.into(),
            phase: None,
        }),
        timestamp: OffsetDateTime::UNIX_EPOCH,
    })
}

fn completed() -> RoderEvent {
    RoderEvent::TurnCompleted(TurnCompleted {
        thread_id: "side-1".into(),
        turn_id: "side-turn".into(),
        usage: None,
        finish_reason: None,
        timestamp: OffsetDateTime::UNIX_EPOCH,
    })
}

fn screen(app: &mut App, width: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, 24)).unwrap();
    terminal.draw(|f| app.render(f)).unwrap();
    let buffer = terminal.backend().buffer();
    (0..24)
        .map(|y| {
            (0..width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
                + "\n"
        })
        .collect()
}

#[tokio::test]
async fn side_and_btw_ask_in_a_separate_thread_and_leave_the_main_one_alone() {
    for command in ["side", "btw"] {
        let (mut app, client) = app();
        app.active_turn_id = Some("main-turn".into());
        app.run_slash_command_invocation(command.into(), "why is that?".into())
            .await;
        settle(&mut app).await;
        assert_eq!(methods(&client), ["thread/side/start", "turn/start"]);
        {
            let requests = client.requests.lock().unwrap();
            let start = requests[0].params.as_ref().unwrap();
            assert_eq!(start["threadId"], app.thread_id);
            let turn = requests[1].params.as_ref().unwrap();
            assert_eq!(turn["threadId"], "side-1");
            assert_eq!(turn["input"][0]["text"], "why is that?");
        }

        let started = RoderEvent::TurnStarted(TurnStarted {
            thread_id: "side-1".into(),
            turn_id: "side-turn".into(),
            runtime_profile: Default::default(),
            timestamp: OffsetDateTime::UNIX_EPOCH,
        });
        deliver(&mut app, &client, started).await;
        deliver(&mut app, &client, text("Because of the cache.")).await;
        assert!(app.is_ui_live());
        deliver(&mut app, &client, completed()).await;

        assert!(!app.side_chat.open.as_ref().unwrap().is_busy());
        for width in [80, 160] {
            let screen = screen(&mut app, width);
            assert!(screen.contains("why is that?"), "{screen}");
            assert!(screen.contains("Because of the cache."), "{screen}");
            assert!(screen.contains("Esc close and discard"), "{screen}");
        }
        let main = rendered_timeline_text(&mut app);
        assert!(!main.contains("why is that?") && !main.contains("cache"));
        assert_eq!(app.active_turn_id.as_deref(), Some("main-turn"));
        assert_eq!(app.agent_activity.count(), 0);
    }
}

#[tokio::test]
async fn follow_ups_reuse_the_thread_and_closing_deletes_it() {
    let (mut app, client) = app();
    app.run_slash_command_invocation("side".into(), String::new())
        .await;
    assert!(app.side_chat.is_open());
    assert!(
        methods(&client).is_empty(),
        "nothing to clean up until a question is asked"
    );
    app.handle_input_event(Event::Paste("first\r\nline".into()))
        .await;
    press(&mut app, KeyCode::Enter).await;
    // Typed before the thread exists.
    for ch in "q e".chars() {
        press(&mut app, KeyCode::Char(ch)).await;
    }
    press(&mut app, KeyCode::Enter).await;
    settle(&mut app).await;
    assert_eq!(
        methods(&client),
        ["thread/side/start", "turn/start", "turn/start"]
    );
    {
        let requests = client.requests.lock().unwrap();
        let sent =
            |index: usize| requests[index].params.as_ref().unwrap()["input"][0]["text"].clone();
        assert_eq!(sent(1), "first\nline");
        assert_eq!(sent(2), "q e");
    }
    assert!(composer_text(&app.composer).is_empty());

    press(&mut app, KeyCode::Esc).await;
    assert!(!app.side_chat.is_open());
    app.finish_side_chats().await;
    let last = client.requests.lock().unwrap().last().unwrap().clone();
    assert_eq!(last.method, "thread/side/end");
    assert_eq!(last.params.unwrap()["threadId"], "side-1");

    deliver(&mut app, &client, text("late")).await;
    assert_eq!(app.agent_activity.count(), 0);
    assert!(!rendered_timeline_text(&mut app).contains("late"));
}

#[tokio::test]
async fn closing_while_the_thread_is_being_created_still_deletes_it() {
    let (mut app, client) = app();
    app.run_slash_command_invocation("side".into(), "quick".into())
        .await;
    press(&mut app, KeyCode::Esc).await;
    app.finish_side_chats().await;
    assert_eq!(methods(&client), ["thread/side/start", "thread/side/end"]);
}

#[tokio::test]
async fn an_approval_for_a_side_chat_is_answered_over_the_panel() {
    let (mut app, client) = app();
    app.run_slash_command_invocation("side".into(), "read it".into())
        .await;
    settle(&mut app).await;
    let approval = RoderEvent::ApprovalRequested(ApprovalRequested {
        thread_id: "side-1".into(),
        turn_id: "side-turn".into(),
        approval_id: "approval".into(),
        tool_id: "tool".into(),
        tool_name: "read_file".into(),
        reason: None,
        timestamp: OffsetDateTime::UNIX_EPOCH,
    });
    deliver(&mut app, &client, approval).await;
    assert!(app.confirm_dialog.is_some());
    press(&mut app, KeyCode::Char('x')).await;
    let chat = app.side_chat.open.as_ref().unwrap();
    assert!(
        composer_text(&chat.input).is_empty(),
        "the dialog has focus"
    );
    deliver(&mut app, &client, completed()).await;
    assert!(app.confirm_dialog.is_none());
}

#[tokio::test]
async fn failures_show_in_the_panel_and_other_backends_say_why() {
    let (mut app, _) = app();
    app.client.response_error = Some(roder_protocol::JsonRpcError {
        code: -32000,
        message: "no thread store".into(),
        data: None,
    });
    app.run_slash_command_invocation("side".into(), "hello".into())
        .await;
    settle(&mut app).await;
    assert!(!app.side_chat.is_live());
    let screen = screen(&mut app, 100);
    assert!(screen.contains("no thread store"), "{screen}");
    press(&mut app, KeyCode::Esc).await;

    app.agent_backend = AgentBackendChoice::Codex;
    app.run_slash_command_invocation("btw".into(), "hello".into())
        .await;
    assert!(!app.side_chat.is_open());
    assert!(rendered_timeline_text(&mut app).contains("need the Roder backend"));
}
