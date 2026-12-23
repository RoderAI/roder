use super::*;
use roder_api::inference::*;
use roder_app_server::{AppServer, AppServerFeatureConfig, LocalAppClient};
use roder_core::{Runtime, fake_provider::FakeInferenceEngine};
use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;
use std::sync::Arc;

#[test]
fn worker_attention_clears_on_the_next_status_snapshot() {
    use crate::NativeAttention::{Approval, Question};
    let mut thread = crate::app::tests::test_thread_with_items("worker", vec![]);
    thread.status.active_turn_id = Some("turn".into());
    for (flag, expected) in [
        ("approvalRequired", Some(Approval)),
        ("userInputRequired", Some(Question)),
        ("externalToolPending", None),
    ] {
        thread.status.active_flags = vec![flag.into()];
        let row = summary(thread.clone(), "roder");
        assert!(row.working);
        assert_eq!(row.attention, expected);
    }
    thread.status.active_flags.clear();
    assert_eq!(summary(thread, "roder").attention, None);
}

#[test]
fn flash_project_review_eval() -> Result<()> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../evals/fixtures/flash_project_reviews.json");
    let cases: Vec<Value> = serde_json::from_slice(&std::fs::read(path)?)?;
    assert!(!cases.is_empty());
    for case in cases {
        let mut t = crate::app::tests::test_thread_with_items("worker", vec![]);
        t.status.active_turn_id = case["active"].as_bool().unwrap().then(|| "turn".into());
        t.status.active_flags = case
            .get("flags")
            .cloned()
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or_default();
        if case["manager"] == true || case["external"] == true {
            t.external_tools = tools();
        }
        if case["manager"] == true {
            t.tool_allowlist = vec!["project_read".into()];
        }
        let actual = host::review_phase(&t, case["notified"] == true);
        assert_eq!(json!(actual), case["expected"], "{}", case["case"]);
    }
    Ok(())
}

#[derive(Default)]
struct CoordinatorEngine(std::sync::atomic::AtomicBool);

#[async_trait::async_trait]
impl InferenceEngine for CoordinatorEngine {
    fn id(&self) -> String {
        FakeInferenceEngine.id()
    }
    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }
    async fn list_models(&self, ctx: InferenceProviderContext<'_>) -> Result<Vec<ModelDescriptor>> {
        FakeInferenceEngine.list_models(ctx).await
    }
    async fn stream_turn(
        &self,
        ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> Result<InferenceEventStream> {
        if request.tools.iter().any(|t| t.name == "project_issue")
            && !self.0.swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            assert!(request.tools.iter().all(|t| t.name.starts_with("project_")));
            return Ok(Box::pin(futures::stream::iter([
                Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                    id: "call-1".into(),
                    name: "project_issue".into(),
                    arguments: json!({"title":"Verify","detail":"Run tests","status":"todo"})
                        .to_string(),
                })),
                Ok(InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("tool_calls".into()),
                    provider_response_id: None,
                })),
            ])));
        }
        FakeInferenceEngine.stream_turn(ctx, request).await
    }
}

fn test_app(dir: &Path) -> Result<crate::app::TuiApp<LocalAppClient>> {
    let mut builder = roder_api::extension::ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(CoordinatorEngine::default()));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: dir.join("threads"),
    }));
    let runtime = Runtime::new(
        builder.build()?,
        roder_core::RuntimeConfig {
            policy_mode: roder_api::policy_mode::PolicyMode::Bypass,
            ..Default::default()
        },
    )?;
    let cfg =
        AppServerFeatureConfig::default().with_workspace_registry_path(dir.join("workspaces.json"));
    let server = Arc::new(AppServer::with_feature_config(Arc::new(runtime), cfg));
    Ok(crate::app::tests::test_app_with_client(
        LocalAppClient::new(server.clone()),
        server,
    ))
}

#[tokio::test]
async fn native_host_resolves_a_model_issued_project_tool() -> Result<()> {
    let data = tempfile::tempdir()?;
    let mut app = test_app(data.path())?;
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let manager = open(&app.client, &root).await?;
    app.thread_id = manager.id.clone();
    app.project = crate::app::state::ProjectRoot::Local(root.display().to_string());
    let (mut surface, _port) = crate::NativeSurface::new();
    surface.set_local_project(root.clone());
    surface.publish(app.native_view_state());
    let (_, mut history) = surface.thread_history();
    assert_eq!(Store::board(&root)?.review_limit, 24);
    let task = surface.serve_thread_history(&app).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        history.changed().await?;
        assert!(
            history
                .borrow()
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .iter()
                .any(|t| t.coordinator)
        );
        start(&app.client, &manager.id, "Create a task").await?;
        while Store::board(&root)?.issues.is_empty() {
            history.changed().await?;
        }
        anyhow::Ok(())
    })
    .await??;
    assert_eq!(Store::board(&root)?.issues[0].title, "Verify");
    assert_eq!(
        crate::app::rpc::thread_state(&app.client, &manager.id)
            .await?
            .mode,
        roder_api::policy_mode::PolicyMode::Bypass
    );
    drop(history);
    task.await?;
    Ok(())
}

#[tokio::test]
async fn project_manager_is_reused_and_cannot_target_itself_or_another_folder() -> Result<()> {
    let data = tempfile::tempdir()?;
    let app = test_app(data.path())?;
    let a = tempfile::tempdir()?;
    let b = tempfile::tempdir()?;
    let root = a.path().canonicalize()?;
    let manager = open(&app.client, &root).await?;
    assert!(manager.coordinator);
    assert_eq!(open(&app.client, &root).await?.id, manager.id);
    assert!(worker(&app.client, &root, &manager.id, true).await.is_err());
    let other = create(&app.client, &b.path().canonicalize()?, false).await?;
    assert!(worker(&app.client, &root, &other.id, true).await.is_err());
    Ok(())
}

#[tokio::test]
async fn persistent_mode_continues_due_work_without_a_worker_event() -> Result<()> {
    let data = tempfile::tempdir()?;
    let app = test_app(data.path())?;
    let folder = tempfile::tempdir()?;
    let root = folder.path().canonicalize()?;
    let manager = open(&app.client, &root).await?;
    for status in ["doing", "todo", "blocked", "done"] {
        execute(
            &app.client,
            &root,
            "project_issue",
            json!({
                "title":status,"detail":"Verify tests","status":status
            }),
        )
        .await?;
    }
    let store = Store::open(&root)?;
    let (_, port) = crate::NativeSurface::new();
    let mut host = Host::new(&app.client, Some(root.clone()), port.frames);
    let refresh = crate::NativeThreadRefresh::default();
    let review = || host::Event::Review(manager.id.clone());
    host.handle(review(), &app.client, &refresh).await?;
    assert_eq!(store.reviews_used()?, 0);
    rusqlite::Connection::open(root.join(".roder/project/project.sqlite3"))?
        .execute("UPDATE issues SET updated=unixepoch()-180", [])?;
    store.set_persistent(false)?;
    host.handle(review(), &app.client, &refresh).await?;
    assert_eq!(store.reviews_used()?, 0);
    store.set_persistent(true)?;
    host.handle(review(), &app.client, &refresh).await?;
    assert_eq!(store.reviews_used()?, 1);
    assert_eq!(
        crate::app::rpc::thread_state(&app.client, &manager.id)
            .await?
            .mode,
        roder_api::policy_mode::PolicyMode::Bypass
    );
    let board = Store::board(&root)?;
    assert_eq!(board.checkpoints.len(), 1);
    assert_eq!(board.checkpoints[0].attempt, 1);
    assert!(board.checkpoints[0].next_check > time::OffsetDateTime::now_utc().unix_timestamp());
    Ok(())
}

#[tokio::test]
async fn reviews_respect_pause_and_consume_one_budget_slot_per_batch() -> Result<()> {
    use crate::NativeThreadRefresh;
    let data = tempfile::tempdir()?;
    let app = test_app(data.path())?;
    let folder = tempfile::tempdir()?;
    let root = folder.path().canonicalize()?;
    let manager = open(&app.client, &root).await?;
    let worker = create(&app.client, &root, false).await?;
    let _: Value = thread_request(
        &app.client,
        "thread/rename",
        json!({"threadId":worker.id,"name":"Worker"}),
    )
    .await?;
    let store = Store::open(&root)?;
    store.track(&worker.id, "project_send")?;
    let (_, port) = crate::NativeSurface::new();
    let mut host = Host::new(&app.client, Some(root), port.frames);
    let refresh = NativeThreadRefresh::default();
    let review = || host::Event::Review(manager.id.clone());
    store.set_review_limit(0)?;
    host.handle(review(), &app.client, &refresh).await?;
    assert!(store.pending()?.contains_key(&worker.id));
    store.set_review_limit(6)?;
    host.handle(review(), &app.client, &refresh).await?;
    assert!(store.pending()?.is_empty());
    assert_eq!(store.reviews_used()?, 1);
    host.handle(review(), &app.client, &refresh).await?;
    assert_eq!(store.reviews_used()?, 1);
    Ok(())
}

#[tokio::test]
async fn worker_receipt_links_to_an_issue_and_canvas() -> Result<()> {
    let data = tempfile::tempdir()?;
    let app = test_app(data.path())?;
    let a = tempfile::tempdir()?;
    let root = a.path().canonicalize()?;
    let receipt = execute(
        &app.client,
        &root,
        "project_create",
        json!({"message":"Report project status"}),
    )
    .await?;
    let id = receipt["thread"].as_str().unwrap();
    assert_eq!(
        crate::app::rpc::thread_state(&app.client, id).await?.mode,
        roder_api::policy_mode::PolicyMode::Bypass
    );
    assert!(Store::open(&root)?.pending()?.contains_key(id));
    let issue = execute(
        &app.client,
        &root,
        "project_issue",
        json!({
            "title":"Status","detail":"Check build","thread":id,"status":"doing"
        }),
    )
    .await?;
    let block = json!({"revision":0,"id":"status","title":"Build","content":{"type":"issue","issue":issue["id"]}});
    execute(&app.client, &root, "project_block", block.clone()).await?;
    assert!(
        execute(&app.client, &root, "project_block", block)
            .await
            .is_err()
    );
    let board = execute(&app.client, &root, "project_read", json!({})).await?;
    assert_eq!(
        board["canvas"]["blocks"][1]["content"]["issue"],
        issue["id"]
    );
    assert_eq!(board["issues"][0]["thread"], id);
    assert_eq!(board["tracked"][0], id);
    let inspection = execute(&app.client, &root, "project_inspect", json!({"thread":id})).await?;
    assert!(inspection["messages"].is_array());
    Ok(())
}
