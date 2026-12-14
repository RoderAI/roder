use super::*;
use serde_json::json;

fn place(target_id: u64, after: bool) -> NativeQueueAction {
    NativeQueueAction::Move { target_id, after }
}

fn rows(items: serde_json::Value) -> JsonRpcResponse {
    JsonRpcResponse {
        jsonrpc: "2.0".into(),
        id: None,
        result: Some(items),
        error: None,
    }
}

#[tokio::test]
async fn desktop_disconnect_hands_off_waiting_prompts_once_after_start_acknowledgement() {
    let (client, mut replies) = ControlledClient::new(5);
    let mut app = app(client.clone());
    let start = replies.pop_front().unwrap();
    for (sender, result) in replies.into_iter().zip([
        json!([[7, "restored"]]),
        json!([]),
        json!([[7, "restored"], [8, "next"]]),
        json!([[7, "restored"], [8, "next"], [9, "last"]]),
    ]) {
        sender.send(rows(result)).unwrap();
    }
    app.start_prepared_prompt(prompt("initial")).await;
    client.wait_requests(1).await;
    app.queue_prepared_prompt(prompt("next"));
    app.queue_prepared_prompt(prompt("last"));
    assert!(app.sync_desktop_queue().await);
    assert_eq!(app.desktop_queue.rows, [(7, "restored".into())]);
    assert_eq!(app.queued_prompt_count(), 2);
    start.send(accepted("in-progress")).unwrap();
    app.flush_desktop_queue().await;
    app.flush_desktop_queue().await;
    assert!(app.queued_prompts.is_empty());
    let calls = client.requests.lock().unwrap();
    assert_eq!(calls.len(), 5);
    assert_eq!(calls[0].method, "turn/start");
    assert_eq!(calls[1].params.as_ref().unwrap()["action"], "list");
    assert_eq!(calls[2].params.as_ref().unwrap()["action"], "previews");
    for (request, display) in calls[3..].iter().zip(["next", "last"]) {
        let params = request.params.as_ref().unwrap();
        assert_eq!(params["action"], "add");
        assert_eq!(params["threadId"], "thread-test");
        assert_eq!(params["display"], display);
    }
}

#[tokio::test]
async fn desktop_restore_preserves_queue_order_across_thread_changes() {
    let (client, replies) = ControlledClient::new(4);
    let mut app = app(client.clone());
    for (sender, result) in replies.into_iter().zip([
        json!([[7, "restored"]]),
        json!([]),
        json!([[7, "restored"], [8, "follow-up"]]),
        json!([]),
    ]) {
        sender.send(rows(result)).unwrap();
    }
    assert!(app.sync_desktop_queue().await);
    app.start_prepared_prompt(prompt("follow-up")).await;
    assert!(app.pending_turn_requests.is_empty());
    app.thread_id = "other".into();
    assert!(app.sync_desktop_queue().await);
    assert!(app.desktop_queue.rows.is_empty());
    assert!(app.queued_prompts.is_empty());
    assert!(app.can_dispatch_prompt());
    let calls = client.requests.lock().unwrap();
    assert_eq!(calls[2].params.as_ref().unwrap()["threadId"], "thread-test");
    assert_eq!(calls[2].params.as_ref().unwrap()["action"], "add");
    assert_eq!(
        calls[3].params,
        Some(json!({"action":"list","threadId":"other"}))
    );
}

#[tokio::test]
async fn desktop_lost_add_response_never_replays_an_image_or_overwrites_a_draft() {
    let (client, replies) = ControlledClient::new(3);
    let mut app = app(client.clone());
    for (sender, response) in replies.into_iter().zip([
        rejected("connection lost"),
        rows(json!([[10, "attached"]])),
        rows(json!([])),
    ]) {
        sender.send(response).unwrap();
    }
    let mut item = prompt("attached");
    item.images.push(InputImage {
        image_url: "data:image/png;base64,AA==".into(),
    });
    app.queue_prepared_prompt(item.clone());
    app.composer.insert_str("draft");
    assert!(app.sync_desktop_queue().await);
    assert_eq!(app.desktop_queue.rows, [(10, "attached".into())]);
    assert_eq!(composer_text(&app.composer), "draft");
    assert!(app.queued_prompts.is_empty());
    let retained = app.prompt_admission.take_recovery("thread-test").unwrap();
    assert_eq!(retained.images, item.images);
    app.flush_desktop_queue().await;
    assert_eq!(client.requests.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn desktop_edit_preserves_draft_on_save_failure_and_retries_in_place() {
    let (client, replies) = ControlledClient::new(4);
    let mut app = app(client.clone());
    app.desktop_queue.rows = vec![(3, "original".into()), (4, "later".into())];
    for (sender, response) in replies.into_iter().zip([
        rows(json!(["token",[{"type":"text","text":"original"}]])),
        rejected("network unavailable"),
        rows(json!([[3, "original revised"], [4, "later"]])),
        rows(json!([])),
    ]) {
        sender.send(response).unwrap();
    }
    app.change_desktop_queue(3, NativeQueueAction::Edit).await;
    assert_eq!(app.desktop_queue.rows.len(), 2);
    assert_eq!(app.desktop_queue.editing(), Some(3));
    app.composer.insert_str(" revised");
    app.finish_queue_edit(3, true).await;
    assert_eq!(composer_text(&app.composer), "original revised");
    assert_eq!(app.desktop_queue.editing(), Some(3));
    app.edit_queue_key(3, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
        .await;
    assert!(app.desktop_queue.editing().is_none());
    assert!(composer_text(&app.composer).is_empty());
    assert_eq!(app.desktop_queue.rows[0], (3, "original revised".into()));
    let calls = client.requests.lock().unwrap();
    let params = calls[2].params.as_ref().unwrap();
    assert_eq!(params["action"], "saveEdit");
    assert_eq!(params["token"], "token");
    assert_eq!(params["input"][0]["text"], "original revised");
}

#[tokio::test]
async fn desktop_edit_cancel_on_close_keeps_the_original_queued() {
    let (client, replies) = ControlledClient::new(2);
    let mut app = app(client.clone());
    app.desktop_queue.rows = vec![(1, "original".into())];
    for (sender, response) in replies.into_iter().zip([
        rows(json!(["token",[{"type":"text","text":"original"}]])),
        rows(json!([[1, "original"]])),
    ]) {
        sender.send(response).unwrap();
    }
    app.change_desktop_queue(1, NativeQueueAction::Edit).await;
    app.composer.insert_str(" draft");
    app.flush_desktop_queue().await;
    assert!(app.desktop_queue.editing().is_none());
    assert!(composer_text(&app.composer).is_empty());
    assert_eq!(app.desktop_queue.rows[0], (1, "original".into()));
    let calls = client.requests.lock().unwrap();
    assert_eq!(calls[1].params.as_ref().unwrap()["action"], "cancelEdit");
}

#[tokio::test]
async fn local_move_uses_visible_ids_and_preserves_the_steered_payload() {
    let (client, mut replies) = ControlledClient::new(1);
    let mut app = app(client);
    let (mut host, _) = NativeSurface::new();
    app.active_turn_id = Some("live".into());
    let mut first = prompt("first");
    first.message = "first with file context".into();
    first.images.push(InputImage {
        image_url: "data:image/png;base64,AA==".into(),
    });
    first.preview_paths.push("file.png".into());
    let mut foreign = prompt("another thread");
    foreign.thread_id = Some("other".into());
    let second = prompt("second");
    let third = prompt("third");
    let [a, b, c, other] = [&first, &second, &third, &foreign].map(|p| p.client_id);
    for item in [first.clone(), foreign.clone(), second, third] {
        app.queue_prepared_prompt(item);
    }
    let order = |app: &TuiApp<ControlledClient>| {
        app.native_view_state()
            .queued
            .into_iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>()
    };
    app.handle_native_command(NativeInput::Queue(a, place(c, true)), &mut host)
        .await;
    assert_eq!(order(&app), [b, c, a]);
    assert_eq!(
        app.native_view_state().queued_previews[&a],
        PathBuf::from("file.png")
    );
    app.handle_native_command(NativeInput::Queue(a, place(c, false)), &mut host)
        .await;
    assert_eq!(order(&app), [b, a, c]);

    for (id, action) in [
        (a, place(other, true)),
        (other, place(c, false)),
        (a, place(a, false)),
        (c, NativeQueueAction::Remove),
        (b, place(c, true)),
    ] {
        app.handle_native_command(NativeInput::Queue(id, action), &mut host)
            .await;
    }
    assert_eq!(order(&app), [b, a]);
    assert_eq!(app.queued_prompts.pop_front_for("other"), Some(foreign));
    app.handle_native_command(NativeInput::Queue(a, NativeQueueAction::Steer), &mut host)
        .await;
    assert_eq!(order(&app), [b]);
    assert!(app.native_view_state().queued_previews.is_empty());
    first.thread_id = Some(app.thread_id.clone());
    assert_eq!(app.pending_turn_requests[0].prompt, first);
    replies.pop_front().unwrap().send(accepted("live")).unwrap();
    settle(&mut app).await;
}

#[tokio::test]
async fn editing_a_queued_item_never_overwrites_a_draft() {
    let mut app = app(ControlledClient::new(0).0);
    let (mut host, _) = NativeSurface::new();
    let item = prompt("queued");
    let id = item.client_id;
    app.queue_prepared_prompt(item);
    app.composer.insert_str("draft");
    app.handle_native_command(NativeInput::Queue(id, NativeQueueAction::Edit), &mut host)
        .await;
    assert_eq!(composer_text(&app.composer), "draft");
    assert_eq!(app.queued_prompt_count(), 1);
    app.composer = composer_textarea(app.theme);
    app.handle_native_command(NativeInput::Queue(id, NativeQueueAction::Edit), &mut host)
        .await;
    assert_eq!(composer_text(&app.composer), "queued");
    assert_eq!(app.queued_prompt_count(), 0);
}

#[tokio::test]
async fn desktop_move_uses_authoritative_rows_and_refreshes_a_stale_drop() {
    let (client, replies) = ControlledClient::new(6);
    let mut app = app(client.clone());
    for (sender, response) in replies.into_iter().zip([
        rows(json!([[1, "first"], [2, "second"]])),
        rows(json!([[2, "data:image/png;base64,SGVsbG8="]])),
        rows(json!([[2, "second"], [1, "first"], [3, "new"]])),
        rows(json!([[3, "file:///not-a-local-preview.png"]])),
        rejected("Prompt already dispatched or removed"),
        rows(json!([[1, "first"], [3, "new"]])),
    ]) {
        sender.send(response).unwrap();
    }
    assert!(app.sync_desktop_queue().await);
    let preview = app.desktop_queue.previews[&2].clone();
    assert_eq!(std::fs::read(&preview).unwrap(), b"Hello");
    app.change_desktop_queue(1, place(2, true)).await;
    assert_eq!(app.desktop_queue.previews, HashMap::from([(2, preview)]));
    assert_eq!(
        app.desktop_queue.rows,
        [(2, "second".into()), (1, "first".into()), (3, "new".into())]
    );
    app.change_desktop_queue(3, place(2, false)).await;
    assert!(app.sync_desktop_queue().await);
    assert!(app.desktop_queue.previews.is_empty());
    assert_eq!(
        app.desktop_queue.rows,
        [(1, "first".into()), (3, "new".into())]
    );
    let calls = client.requests.lock().unwrap();
    assert!(calls.iter().all(|r| r.method == "desktop/queue"));
    assert_eq!(
        calls[1].params,
        Some(json!({"action":"previews", "threadId":"thread-test", "ids":[1, 2]}))
    );
    assert_eq!(
        calls[2].params,
        Some(json!({
            "action":"move", "threadId":"thread-test", "id":1, "targetId":2, "after":true
        }))
    );
    assert_eq!(
        calls[3].params,
        Some(json!({"action":"previews", "threadId":"thread-test", "ids":[3]}))
    );
    assert_eq!(
        calls[5].params,
        Some(json!({"action":"list", "threadId":"thread-test"}))
    );
}

#[tokio::test]
async fn dispatched_images_survive_queue_reset_and_missing_images_keep_the_label() {
    let (client, replies) = ControlledClient::new(2);
    let mut app = app(client);
    for (sender, result) in replies.into_iter().zip([
        json!([
            "compare\nattached images: a.png, b.png",
            ["data:image/png;base64,AA==", "data:image/png;base64,AQ=="]
        ]),
        json!(["attached image: unavailable.png", []]),
    ]) {
        sender.send(rows(result)).unwrap();
    }
    app.show_dispatched_prompt("thread", "first").await;
    app.desktop_queue = Default::default();
    app.show_dispatched_prompt("thread", "second").await;
    let frame = app.native_view_state();
    let messages = &frame.messages[frame.messages.len() - 2..];
    assert_eq!(messages[0].images.len(), 2);
    assert_eq!(std::fs::read(&messages[0].images[0]).unwrap(), [0]);
    assert_eq!(std::fs::read(&messages[0].images[1]).unwrap(), [1]);
    assert!(messages[1].images.is_empty());
    assert_eq!(messages[1].text, "attached image: unavailable.png");
}

#[tokio::test]
async fn desktop_steer_renders_only_after_acceptance() {
    let (client, replies) = ControlledClient::new(2);
    let mut app = app(client.clone());
    app.active_turn_id = Some("live".into());
    app.desktop_queue.rows.push((9, "follow up".into()));
    let input = pending_turn_input(
        "follow up".into(),
        vec![InputImage {
            image_url: "data:image/png;base64,SGVsbG8=".into(),
        }],
    );
    for (sender, response) in replies
        .into_iter()
        .zip([rejected("turn changed"), rows(json!(input))])
    {
        sender.send(response).unwrap();
    }
    app.change_desktop_queue(9, NativeQueueAction::Steer).await;
    assert_eq!(app.desktop_queue.rows.len(), 1);
    assert!(
        !app.native_view_state()
            .messages
            .iter()
            .any(|m| m.prompt == Some(NativePrompt::Steer))
    );
    app.change_desktop_queue(9, NativeQueueAction::Steer).await;
    assert!(app.desktop_queue.rows.is_empty());
    let state = app.native_view_state();
    let mut steers = state
        .messages
        .iter()
        .filter(|m| m.prompt == Some(NativePrompt::Steer));
    let message = steers.next().unwrap();
    assert_eq!(message.text, "steer: follow up");
    assert_eq!(message.images.len(), 1);
    assert!(steers.next().is_none());
    assert_eq!(client.requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn desktop_add_reuses_the_local_preview_until_removal() {
    let (client, replies) = ControlledClient::new(2);
    let mut app = app(client.clone());
    let mut first = prompt("attached");
    first.preview_paths.push("local.png".into());
    first.images.push(InputImage {
        image_url: "data:image/png;base64,AA==".into(),
    });
    app.queue_prepared_prompt(first);
    for (sender, result) in replies
        .into_iter()
        .zip([json!([[9, "attached"]]), json!([])])
    {
        sender
            .send(JsonRpcResponse {
                jsonrpc: "2.0".into(),
                id: None,
                result: Some(result),
                error: None,
            })
            .unwrap();
    }
    assert!(app.sync_desktop_queue().await);
    assert_eq!(app.desktop_queue.previews[&9], PathBuf::from("local.png"));
    app.change_desktop_queue(9, NativeQueueAction::Remove).await;
    assert!(app.desktop_queue.previews.is_empty());
    let calls = client.requests.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert!(
        !calls[0]
            .params
            .as_ref()
            .unwrap()
            .to_string()
            .contains("local.png")
    );
}
