use std::sync::Mutex;

use roder_api::events::EventEnvelope;
use roder_protocol::{JsonRpcError, JsonRpcNotification, JsonRpcResponse};
use tokio::sync::{Notify, broadcast};

use super::*;
use crate::app::tests::{test_app, test_app_with_client, test_members, test_thread_with_items};

#[derive(Clone)]
struct HistoryClient {
    reported_error: Option<JsonRpcError>,
    latest: Thread,
    older: Thread,
    requests: Arc<Mutex<Vec<JsonRpcRequest>>>,
    waiting: Arc<Notify>,
    release: Arc<Notify>,
    events: broadcast::Sender<EventEnvelope>,
    notifications: broadcast::Sender<JsonRpcNotification>,
}

impl HistoryClient {
    fn new(latest: Thread, older: Thread) -> Self {
        Self {
            reported_error: None,
            latest,
            older,
            requests: Arc::new(Mutex::new(Vec::new())),
            waiting: Arc::new(Notify::new()),
            release: Arc::new(Notify::new()),
            events: broadcast::channel(4).0,
            notifications: broadcast::channel(4).0,
        }
    }

    fn methods(&self) -> Vec<String> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .map(|request| request.method.clone())
            .collect()
    }
}

#[async_trait::async_trait]
impl AppClient for HistoryClient {
    type EventReceiver = broadcast::Receiver<EventEnvelope>;
    type NotificationReceiver = broadcast::Receiver<JsonRpcNotification>;

    async fn send_request(&self, request: JsonRpcRequest) -> JsonRpcResponse {
        self.requests.lock().unwrap().push(request.clone());
        let mut response = JsonRpcResponse {
            jsonrpc: "2.0".to_string(),
            id: request.id,
            result: None,
            error: None,
        };
        let params = request.params.unwrap();
        response.result = match request.method.as_str() {
            "thread/list" if params["cursor"].is_null() => Some(serde_json::json!({
                "data": [self.older], "nextCursor": "more"
            })),
            "thread/list" => {
                assert_eq!(params["cursor"], "more");
                Some(serde_json::json!({"data": [self.latest]}))
            }
            "thread/state" => Some(serde_json::json!({"mode":"default"})),
            "thread/goal/get" => {
                assert_eq!(params["threadId"], self.latest.id);
                Some(serde_json::json!({"goal":{
                    "threadId":self.latest.id,"objective":"Resume this project","status":"paused",
                    "createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z"
                }}))
            }
            "thread/resume" => {
                assert_eq!(params["limit"], RESUME_VISIBLE_TAIL_ITEMS);
                if let Some(error) = self.reported_error.clone() {
                    response.error = Some(error);
                    return response;
                }
                Some(serde_json::json!({
                    "thread": self.latest,
                    "before": "older-page",
                    "hasMore": true,
                    "lifecycle": {"records": [], "corruptRecordCount": 0}
                }))
            }
            "thread/history/read" if params["before"].is_null() => {
                assert_eq!(params["limit"], RESUME_VISIBLE_TAIL_ITEMS);
                Some(serde_json::json!({
                    "thread": self.latest,
                    "before": "older-page",
                    "hasMore": true,
                }))
            }
            "thread/history/read" => {
                assert_eq!(params["before"], "older-page");
                assert_eq!(params["limit"], RESUME_OLDER_BATCH_ITEMS);
                self.waiting.notify_one();
                self.release.notified().await;
                Some(serde_json::json!({
                    "thread": self.older,
                    "before": null,
                    "hasMore": false,
                }))
            }
            "thread/read" => {
                let mut thread = self.latest.clone();
                if params["includeTurns"] == false {
                    thread.turns = None;
                }
                Some(serde_json::json!({"thread": thread}))
            }
            method => panic!("unexpected method: {method}"),
        };
        response
    }

    fn subscribe_events(&self) -> Self::EventReceiver {
        self.events.subscribe()
    }

    fn subscribe_notifications(&self) -> Self::NotificationReceiver {
        self.notifications.subscribe()
    }
}

fn user(id: impl ToString, text: impl ToString) -> Item {
    Item::UserMessage {
        id: id.to_string(),
        text: text.to_string(),
        images: Vec::new(),
        status: None,
    }
}

async fn finish_history(app: &mut TuiApp<HistoryClient>, terminal: bool) {
    app.client.release.notify_one();
    tokio::time::timeout(Duration::from_secs(2), async {
        while !app.poll_older_resume_history(terminal).await {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("page should settle");
}

#[tokio::test]
async fn detached_turn_finished_during_resume_refreshes_history_without_restarting_hooks() {
    let thread = test_thread_with_items("thread-test", vec![user(1, "detached")]);
    let client = HistoryClient::new(thread.clone(), thread);
    let server = Arc::new(AppServer::new(Arc::new(
        roder_core::Runtime::fake().unwrap(),
    )));
    let mut app = test_app_with_client(client.clone(), server);
    app.active_turn_id = Some("completed-during-resume".into());
    app.reconcile_detached_turn().await.unwrap();
    assert!(app.active_turn_id.is_none());
    assert_eq!(app.resume_history.loaded_messages, 1);
    assert_eq!(client.methods(), ["thread/read", "thread/history/read"]);
}

#[tokio::test]
async fn switcher_searches_across_pages_and_resumes_selected_project() {
    use crossterm::event::KeyEvent;
    let mut first = test_thread_with_items("thread-test", vec![]);
    first.cwd = "/work/web".into();
    first.preview = "Client".into();
    let mut second = test_thread_with_items("other", vec![]);
    second.preview = "Fix\nsecurity".into();
    second.cwd = "/work/api".into();
    second.workspace_id = Some("api-workspace".into());
    second.root_id = Some("api-root".into());
    second.status.active_turn_id = Some("live".into());
    second.status.active_flags = vec!["userInputRequired".into()];
    let client = HistoryClient::new(second, first.clone());
    let server = Arc::new(AppServer::new(Arc::new(
        roder_core::Runtime::fake().expect("fake runtime"),
    )));
    let mut app = test_app_with_client(client.clone(), server);
    app.project = crate::app::state::ProjectRoot::Local("/work/web".into());
    let drafts = tempfile::tempdir().unwrap();
    app.enable_drafts(drafts.path().into());
    app.composer.insert_str("web draft");
    app.timeline.restore_scroll(45);
    app.open_thread_switcher().await;
    tokio::time::timeout(Duration::from_secs(2), async {
        while !app.poll_thread_switcher().await {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("thread list");
    assert_eq!(client.methods(), ["thread/list", "thread/list"]);
    assert_eq!(app.palette_matches().len(), 2);
    for c in "api".chars() {
        app.handle_palette_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE), None)
            .await;
    }
    let matches = app.palette_matches();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].entry.item.title, "Fix security");
    assert!(
        matches[0]
            .entry
            .item
            .subtitle
            .as_deref()
            .unwrap()
            .contains("Waiting: input")
    );
    app.handle_palette_key(
        KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL),
        None,
    )
    .await;
    app.palette_query.clear();
    assert_eq!(app.palette_matches()[0].entry.item.icon, Some('*'));
    app.handle_palette_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), None)
        .await;
    assert_eq!(app.thread_id, "other");
    assert_eq!(app.project_cwd(), Some("/work/api"));
    assert_eq!(app.workspace_id.as_deref(), Some("api-workspace"));
    assert_eq!(app.root_id.as_deref(), Some("api-root"));
    assert!(!app.show_palette);
    assert!(app.composer.is_empty());
    app.apply_thread(first);
    assert_eq!(app.composer.lines(), &["web draft"]);
    assert_eq!(app.timeline.saved_scroll(), Some(45));
}

#[tokio::test]
async fn native_history_retry_and_overlap_release_the_gate_without_new_rows() {
    let id = "paged-thread";
    let latest = test_thread_with_items(id, vec![user(1, "saved prompt")]);
    let client = HistoryClient::new(latest.clone(), test_thread_with_items("wrong", vec![]));
    let server = Arc::new(AppServer::new(Arc::new(
        roder_core::Runtime::fake().expect("fake runtime"),
    )));
    let mut app = test_app_with_client(client, server);
    app.load_thread(id.into()).await;
    let (mut host, _port) = NativeSurface::new();
    let request = || NativeInput::MoreHistory { thread: id.into() };
    let initial = app.native_view_state();
    assert!(initial.older_history);
    app.handle_native_command(
        NativeInput::MoreHistory {
            thread: "stale".into(),
        },
        &mut host,
    )
    .await;
    assert!(!app.native_view_state().history_loading);
    app.handle_native_command(request(), &mut host).await;
    app.handle_native_command(request(), &mut host).await;
    assert!(app.native_view_state().history_loading);
    finish_history(&mut app, false).await;
    let failed = app.native_view_state();
    assert!(!failed.history_loading);
    assert!(failed.older_history);
    assert!(failed.history_error.is_some());
    assert!(failed.history_revision > initial.history_revision);
    assert_eq!(
        app.client.methods(),
        [
            "thread/resume",
            "thread/goal/get",
            "thread/state",
            "thread/history/read"
        ]
    );
    app.client.older = latest;
    app.handle_native_command(request(), &mut host).await;
    assert!(app.native_view_state().history_error.is_none());
    finish_history(&mut app, false).await;
    let settled = app.native_view_state();
    assert!(!settled.history_loading);
    assert!(!settled.older_history);
    assert!(settled.history_error.is_none());
    assert!(settled.history_revision > failed.history_revision);
    assert_eq!(settled.loaded_history_items, initial.loaded_history_items);
    assert_eq!(app.timeline.native_messages(app.theme).len(), 1);
}

#[tokio::test]
async fn focus_change_during_prefetch_does_not_consume_or_misroute_the_page() {
    let id = "thread-lead";
    let client = HistoryClient::new(
        test_thread_with_items(id, vec![user(1, "recent")]),
        test_thread_with_items(id, vec![user(0, "old")]),
    );
    let server = Arc::new(AppServer::new(Arc::new(
        roder_core::Runtime::fake().expect("fake runtime"),
    )));
    let mut app = test_app_with_client(client, server);
    app.load_thread(id.into()).await;
    app.team_ui.set_team("team".into(), test_members());
    let original = app.native_view_state();
    app.load_older_resume_history();
    app.cycle_team_focus(true);
    assert!(!app.native_view_state().history_loading);
    finish_history(&mut app, false).await;
    assert!(app.timeline.native_messages(app.theme).is_empty());
    app.cycle_team_focus(false);
    let returned = app.native_view_state();
    assert!(returned.older_history);
    assert!(returned.history_revision > original.history_revision);
    assert_eq!(returned.loaded_history_items, 1);
    app.load_older_resume_history();
    finish_history(&mut app, false).await;
    assert_eq!(app.timeline.native_messages(app.theme)[0].text, "old");
    assert!(!app.native_view_state().older_history);
}

#[tokio::test]
async fn native_history_in_memory_batch_only_applies_to_the_focused_session() {
    let mut app = test_app();
    let id = "thread-lead";
    let count = RESUME_VISIBLE_TAIL_ITEMS + 2;
    app.apply_thread(test_thread_with_items(
        id,
        (0..count).map(|index| user(index, index)).collect(),
    ));
    app.team_ui.set_team("team".into(), test_members());
    let (mut host, _port) = NativeSurface::new();
    let request = || NativeInput::MoreHistory { thread: id.into() };
    let original = app.native_view_state();
    assert!(original.older_history);
    app.cycle_team_focus(true);
    let other = app.native_view_state();
    assert!(!other.older_history);
    assert_eq!(other.loaded_history_items, 0);
    app.handle_native_command(request(), &mut host).await;
    assert_eq!(app.resume_history.loaded_items, RESUME_VISIBLE_TAIL_ITEMS);
    app.cycle_team_focus(false);
    app.handle_native_command(request(), &mut host).await;
    let loaded = app.native_view_state();
    assert_eq!(loaded.loaded_history_items, count);
    assert!(loaded.history_revision > original.history_revision);
    assert!(!loaded.history_loading);
    assert!(!loaded.older_history);
    let rows = app.timeline.native_messages(app.theme);
    assert_eq!(rows[0].text, "0");
    assert_eq!(rows[1].text, "1");
    assert_eq!(rows[2].text, "2");
}

#[test]
fn empty_pages_may_advance_but_never_cycle() {
    let mut app = test_app();
    let id = app.thread_id.clone();
    app.resume_history.before = Some("one".into());
    let page = |cursor: &str| ThreadHistoryReadResult {
        thread: Some(test_thread_with_items(&id, vec![])),
        before: Some(cursor.into()),
        has_more: true,
    };
    app.apply_older_resume_page(page("two")).unwrap();
    assert!(app.apply_older_resume_page(page("one")).is_err());
    assert!(app.apply_older_resume_page(page("two")).is_err());
    assert_eq!(app.resume_history.before.as_deref(), Some("two"));
}

#[tokio::test]
async fn resume_fetches_old_pages_on_scroll_without_overwriting_live_output() {
    let id = "paged-thread";
    let mut latest = test_thread_with_items(
        id,
        (10..30)
            .map(|index| user(index, format!("saved prompt {index}")))
            .collect(),
    );
    latest.status.active_turn_id = Some("live-turn".to_string());
    latest.message_count = Some(100);
    let historical_tool = Item::ToolExecution {
        id: "previous-tool".into(),
        tool_call_id: "previous-tool-call".into(),
        tool_name: "read_file".into(),
        status: ThreadItemStatus::Completed,
        input: Some(serde_json::json!({"path": "old.md"})),
        output: Some("saved tool output".into()),
        error: None,
    };
    let older = test_thread_with_items(
        id,
        vec![
            user(0, "older prompt"),
            historical_tool,
            user(10, "stale overlap"),
        ],
    );
    let client = HistoryClient::new(latest, older);
    let server = Arc::new(AppServer::new(Arc::new(
        roder_core::Runtime::fake().expect("fake runtime"),
    )));
    let mut app = test_app_with_client(client.clone(), server);
    app.load_thread(id.to_string()).await;
    assert_eq!(
        client.methods(),
        ["thread/resume", "thread/goal/get", "thread/state"]
    );
    assert_eq!(
        app.native_view_state().goal.unwrap().objective,
        "Resume this project"
    );
    assert_eq!(app.thread_message_count, 100);
    assert_eq!(app.native_view_state().history_messages, 100);
    assert_eq!(app.native_view_state().loaded_history_messages, 20);
    assert_eq!(app.active_turn_id.as_deref(), Some("live-turn"));
    assert!(app.resume_history.older_items.is_empty());

    app.timeline.render(app.theme, Rect::new(0, 0, 100, 8));
    app.timeline.focus_latest();
    assert!(
        app.timeline
            .handle_key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE,))
    );
    assert_eq!(app.timeline.scroll_offset(), 0);
    // Scrolling up against the top asks for the older page.
    app.handle_mouse(crossterm::event::MouseEvent {
        kind: crossterm::event::MouseEventKind::ScrollUp,
        column: 1,
        row: 1,
        modifiers: KeyModifiers::NONE,
    });
    let now = Instant::now();
    assert!(app.advance_scroll(now));
    assert_eq!(app.next_scroll_frame(now), None);
    app.load_older_resume_history_if_needed();
    tokio::time::timeout(Duration::from_secs(2), client.waiting.notified())
        .await
        .unwrap();
    app.timeline
        .push_assistant_delta_immediate("live output while page is pending", None);
    finish_history(&mut app, true).await;

    assert_eq!(
        client.methods(),
        [
            "thread/resume",
            "thread/goal/get",
            "thread/state",
            "thread/history/read"
        ]
    );
    assert!(
        app.timeline.scroll_offset() > 0,
        "keep the viewport anchored"
    );
    assert!(!app.resume_history.has_older_items());
    assert_eq!(app.resume_history.loaded_items, 22);
    assert_eq!(app.native_view_state().loaded_history_messages, 21);
    let render = app.timeline.render(app.theme, Rect::new(0, 0, 100, 250));
    let text = render.text.to_string();
    assert!(text.contains("older prompt"));
    assert!(text.contains("old.md"));
    assert!(text.contains("live output while page is pending"));
    assert_eq!(text.matches("saved prompt 10").count(), 1);
    assert!(!text.contains("stale overlap"));
}

#[tokio::test]
async fn resume_falls_back_only_when_pagination_is_unavailable() {
    let thread = test_thread_with_items("thread", vec![user(1, "saved prompt")]);
    for (code, message, fallback) in [
        (-32601, "method not found", true),
        (
            -32000,
            "thread store does not support bounded history pagination",
            true,
        ),
        (-32000, "thread/resume is unsupported by this backend", true),
        (-32000, "history index read failed", false),
        (-32012, "forbidden: inactive_tenant", false),
    ] {
        let mut client = HistoryClient::new(thread.clone(), thread.clone());
        client.reported_error = Some(JsonRpcError {
            code,
            message: message.to_string(),
            data: None,
        });
        let result = read_thread(&client, &thread.id).await;
        assert_eq!(result.is_ok(), fallback);
        assert_eq!(
            client.methods(),
            if fallback {
                vec!["thread/resume", "thread/read"]
            } else {
                vec!["thread/resume"]
            }
        );
    }
}

#[tokio::test]
async fn read_only_session_browses_history_without_resume_side_effects() {
    let thread = test_thread_with_items("thread", vec![user(1, "saved prompt")]);
    let mut client = HistoryClient::new(thread.clone(), thread.clone());
    client.reported_error = Some(JsonRpcError {
        code: -32012,
        message: "forbidden: missing_scope".to_string(),
        data: None,
    });

    let read = read_thread(&client, &thread.id).await.unwrap();
    assert_eq!(read.thread.unwrap().turns.unwrap()[0].items.len(), 1);
    assert_eq!(read.before.as_deref(), Some("older-page"));
    assert_eq!(
        client.methods(),
        ["thread/resume", "thread/history/read", "thread/read"]
    );
    let requests = client.requests.lock().unwrap();
    assert_eq!(requests[2].params.as_ref().unwrap()["includeTurns"], false);
}
