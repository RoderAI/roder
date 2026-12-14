use super::*;
use roder_api::extension::ExtensionRegistryBuilder;
use roder_core::{Runtime, fake_provider::FakeInferenceEngine};
use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;

fn input(n: u64) -> Value {
    json!([{"type": "text", "text": format!("prompt {n}")},
           {"type": "image", "imageUrl": format!("file:///image-{n}.png")}])
}

fn server(dir: Option<&Path>) -> Result<Arc<AppServer>> {
    let mut registry = ExtensionRegistryBuilder::new();
    registry.inference_engine(Arc::new(FakeInferenceEngine));
    if let Some(dir) = dir {
        registry.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
            base_path: dir.join("threads"),
        }));
    }
    let runtime = Runtime::new(registry.build()?, Default::default())?;
    Ok(Arc::new(AppServer::new(Arc::new(runtime))))
}

async fn fixture() -> Result<Queue> {
    // Exercise the request handler without a worker consuming the fixtures.
    let queue = Queue::open(server(None)?, Path::new(":memory:"))?;
    for (id, thread) in [(1, "a"), (2, "a"), (3, "a"), (4, "b")] {
        queue
            .request(json!({
                "action":"add", "threadId":thread, "display":"same", "input":input(id)
            }))
            .await?;
    }
    Ok(queue)
}

fn move_prompt(id: u64, target: u64, after: bool) -> Value {
    json!({"action":"move", "threadId":"a", "id":id, "targetId":target, "after":after})
}

#[tokio::test]
async fn edit_holds_dispatch_and_replaces_input_in_the_same_slot() -> Result<()> {
    let queue = fixture().await?;
    let begin = json!({"action":"edit","threadId":"a","id":2});
    let edit = queue.request(begin.clone()).await?;
    assert_eq!(edit[1], input(2));
    assert!(queue.request(begin).await.is_err());
    assert!(queue.request(move_prompt(1, 3, true)).await.is_err());
    let mut recovered = HashSet::from(["a".to_owned()]);
    queue.dispatch("a", &mut recovered).await?;
    assert!(recovered.contains("a"));
    queue
        .request(json!({"action":"list","threadId":"a","token":edit[0]}))
        .await?;
    let mut save = json!({"action":"saveEdit","threadId":"a","id":2,"token":"stale","input":input(5),"display":"edited"});
    assert!(queue.request(save.clone()).await.is_err());
    save["token"] = edit[0].clone();
    let rows = queue.request(save.clone()).await?;
    assert_eq!(rows, json!([[1, "same"], [2, "edited"], [3, "same"]]));
    assert!(queue.request(save).await.is_err());
    let state = queue.state.lock().await;
    assert_eq!(state.store.prompt("a", 2)?.input, input(5));
    assert!(state.edits.is_empty());
    Ok(())
}

#[tokio::test]
async fn abandoned_or_cancelled_edit_preserves_the_original() -> Result<()> {
    let queue = fixture().await?;
    let begin = json!({"action":"edit","threadId":"a","id":1});
    let old = queue.request(begin.clone()).await?;
    queue.state.lock().await.edits.get_mut("a").unwrap().until = Instant::now();
    let current = queue.request(begin).await?;
    assert_eq!(current[1], input(1));
    let cancel = |token: &Value| json!({"action":"cancelEdit","threadId":"a","id":1,"token":token});
    queue.request(cancel(&old[0])).await?;
    assert!(queue.request(move_prompt(1, 2, true)).await.is_err());
    queue.request(cancel(&current[0])).await?;
    assert_eq!(
        queue
            .request(json!({"action":"take","threadId":"a","id":1}))
            .await?,
        input(1)
    );
    Ok(())
}

#[tokio::test]
async fn previews_are_scoped_and_only_return_the_first_embedded_image() -> Result<()> {
    let queue = fixture().await?;
    for thread in ["a", "b", "a"] {
        queue
            .request(json!({
                "action":"add", "threadId":thread, "display":"attached",
                "input":[
                    {"type":"text", "text":"context"},
                    {"type":"image", "imageUrl":"https://example.org/a.jpg"},
                    {"type":"image", "imageUrl":"data:image/png;base64,AA=="},
                    {"type":"image", "imageUrl":"data:image/png;base64,AQ=="}
                ]
            }))
            .await?;
    }
    let previews = queue
        .request(json!({
            "action":"previews", "threadId":"a", "ids":[1, 5, 6, 42]
        }))
        .await?;
    assert_eq!(previews, json!([[5, "data:image/png;base64,AA=="]]));
    let list = queue
        .request(json!({"action":"list","threadId":"a"}))
        .await?;
    assert_eq!(list.as_array().unwrap().len(), 5);
    assert!(!list.to_string().contains("base64"));
    Ok(())
}

#[tokio::test]
async fn moves_whole_prompts_before_and_after_a_stable_target() -> Result<()> {
    let queue = fixture().await?;
    for (request, expected) in [
        (move_prompt(1, 3, true), [2, 3, 1]),
        (move_prompt(1, 2, false), [1, 2, 3]),
        (move_prompt(1, 3, false), [2, 1, 3]),
        (move_prompt(3, 2, true), [2, 3, 1]),
        (move_prompt(2, 2, true), [2, 3, 1]),
    ] {
        let rows = queue.request(request).await?;
        assert_eq!(rows, json!(expected.map(|id| (id, "same"))));
        assert_eq!(
            queue
                .request(json!({"action":"list","threadId":"a"}))
                .await?,
            rows
        );
    }
    for id in [2, 3, 1] {
        let payload = queue
            .request(json!({"action":"take","threadId":"a","id":id}))
            .await?;
        assert_eq!(payload, input(id));
    }
    Ok(())
}

#[tokio::test]
async fn stale_or_cross_thread_moves_leave_the_remaining_prompts_intact() -> Result<()> {
    let queue = fixture().await?;
    queue
        .request(json!({"action":"take","threadId":"a","id":2}))
        .await?;
    for other in [2, 4] {
        assert!(queue.request(move_prompt(other, 3, true)).await.is_err());
        assert!(queue.request(move_prompt(1, other, false)).await.is_err());
    }
    for (thread, expected) in [("a", vec![1, 3]), ("b", vec![4])] {
        let rows = queue
            .request(json!({"action":"list","threadId":thread}))
            .await?;
        assert_eq!(
            rows,
            json!(expected.iter().map(|id| (id, "same")).collect::<Vec<_>>())
        );
    }
    Ok(())
}

#[tokio::test]
async fn reopen_preserves_order_attachments_removals_and_thread_scope() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("queue.sqlite3");
    let queue = Queue::open(server(None)?, &db)?;
    let image = "data:image/png;base64,AA==";
    let with_image = json!([{"type":"text","text":"photo"},{"type":"image","imageUrl":image}]);
    for (thread, display, input) in [
        ("a", "one", input(1)),
        ("a", "two", input(2)),
        ("a", "photo", with_image.clone()),
        ("b", "four", input(4)),
    ] {
        queue
            .request(json!({"action":"add","threadId":thread,"display":display,"input":input}))
            .await?;
    }
    queue.request(move_prompt(3, 1, false)).await?;
    queue
        .request(json!({"action":"take","threadId":"a","id":2}))
        .await?;
    drop(queue);
    let queue = Queue::open(server(None)?, &db)?;
    assert_eq!(
        queue
            .request(json!({"action":"list","threadId":"a"}))
            .await?,
        json!([[3, "photo"], [1, "one"]])
    );
    assert_eq!(
        queue
            .request(json!({"action":"previews","threadId":"a","ids":[3]}))
            .await?,
        json!([[3, image]])
    );
    assert_eq!(
        queue
            .request(json!({"action":"list","threadId":"b"}))
            .await?,
        json!([[4, "four"]])
    );
    assert_eq!(
        queue
            .request(json!({"action":"take","threadId":"a","id":3}))
            .await?,
        with_image
    );
    Ok(())
}

#[tokio::test]
async fn failed_steer_blocks_automatic_dispatch_of_a_fresh_prompt() -> Result<()> {
    let queue = fixture().await?;
    assert!(
        queue
            .request(json!({"action":"steer","threadId":"a","id":1,"turnId":"missing"}))
            .await
            .is_err()
    );
    let state = queue.state.lock().await;
    let prompt = state.store.prompt("a", 1)?;
    assert_eq!(prompt.error.as_deref(), Some(INTERRUPTED));
    assert_eq!(prompt.input, input(1));
    assert_eq!(state.store.ready_threads()?, ["b"]);
    Ok(())
}

#[tokio::test]
async fn interrupted_admission_is_never_automatically_replayed_or_skipped() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("queue.sqlite3");
    let mut store = Store::open(&db)?;
    for thread in ["a", "a", "b"] {
        store.add(thread, "queued", &[json!({"type":"text","text":"hello"})])?;
    }
    store.set_error("a", 1, Some(INTERRUPTED))?;
    drop(store);
    let queue = Queue::open(server(None)?, &db)?;
    assert_eq!(queue.state.lock().await.store.ready_threads()?, ["b"]);
    let rows = queue
        .request(json!({"action":"list","threadId":"a"}))
        .await?;
    assert!(rows[0][1].as_str().unwrap().contains(INTERRUPTED));
    // A rejected manual steer must leave the same warning and payload in place.
    assert!(
        queue
            .request(json!({"action":"steer","threadId":"a","id":1,"turnId":"missing"}))
            .await
            .is_err()
    );
    assert_eq!(
        queue
            .request(json!({"action":"list","threadId":"a"}))
            .await?,
        rows
    );
    queue
        .request(json!({"action":"take","threadId":"a","id":1}))
        .await?;
    assert!(
        queue
            .state
            .lock()
            .await
            .store
            .ready_threads()?
            .contains(&"a".into())
    );
    Ok(())
}

#[tokio::test]
async fn delivery_returns_all_embedded_images_only_to_the_matching_turn() -> Result<()> {
    let queue = fixture().await?;
    let first = "data:image/png;base64,AA==";
    let second = "data:image/jpeg;base64,AQ==";
    let mut state = queue.state.lock().await;
    let mut entry = state.store.prompt("a", 1)?;
    entry.display = "photos".into();
    entry.input = json!([
        {"type":"image","imageUrl":first},
        {"type":"image","imageUrl":"file:///local.png"},
        {"type":"image","imageUrl":"https://example.org/image.png"},
        {"type":"image","imageUrl":second}
    ]);
    state.record_delivery("a", "turn", entry);
    drop(state);
    for (thread, turn, expected) in [
        ("b", "turn", Value::Null),
        ("a", "other", Value::Null),
        ("a", "turn", json!(["photos", [first, second]])),
        ("a", "turn", json!(["photos", [first, second]])),
    ] {
        assert_eq!(
            queue
                .request(json!({"action":"delivered","threadId":thread,"turnId":turn}))
                .await?,
            expected
        );
    }
    Ok(())
}

#[tokio::test]
async fn cold_daemon_starts_saved_followups_in_order_without_a_window() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let db = root.join("queue.sqlite3");
    let queue = Queue::open(server(Some(root))?, &db)?;
    let workspace = queue
        .rpc(
            "workspace/create",
            json!({"roots":[{"path":root}],"defaultRootPath":root}),
        )
        .await?;
    let start = queue
        .rpc(
            "thread/start",
            json!({"workspaceId":workspace["workspace"]["id"],"model":"mock"}),
        )
        .await?;
    let thread = start["thread"]["id"].as_str().unwrap();
    for display in ["first", "second"] {
        queue
            .request(json!({
                "action":"add","threadId":thread,"display":display,
                "input":[{"type":"text","text":display}]
            }))
            .await?;
    }
    drop(queue);

    // Recreate both the app server and queue. No client sends a list or add RPC.
    let queue = Queue::open(server(Some(root))?, &db)?;
    let finished = async {
        while !queue.is_empty().await {
            let rows = queue.state.lock().await.store.rows(thread).unwrap();
            assert!(
                rows.iter()
                    .all(|(_, text)| matches!(text.as_str(), "first" | "second")),
                "{rows:?}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::select! {
        result = queue.run(false) => panic!("queue stopped: {result:?}"),
        result = tokio::time::timeout(Duration::from_secs(5), finished) => result?,
    }
    let state = queue.state.lock().await;
    assert_eq!(
        state
            .delivered
            .iter()
            .map(|d| d.display.as_str())
            .collect::<Vec<_>>(),
        ["first", "second"]
    );
    assert!(Store::open(&db)?.is_empty()?);
    Ok(())
}
