use super::*;
use roder_api::inference::*;
use roder_app_server::{AppServer, AppServerFeatureConfig, LocalAppClient};
use roder_core::{Runtime, fake_provider::FakeInferenceEngine};
use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;
use std::sync::Arc;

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
    let runtime = Runtime::new(builder.build()?, Default::default())?;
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
    let (refresh, mut history) = surface.thread_history();
    assert_eq!(refresh.project_reviews(), 0);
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
        history.changed().await?;
        anyhow::Ok(())
    })
    .await??;
    assert_eq!(Store::board(&root)?.issues[0].title, "Verify");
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
async fn reviews_require_opt_in_and_consume_one_budget_slot_per_batch() -> Result<()> {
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
    refresh.set_project_reviews(true);
    refresh.set_project_reviews(false);
    host.handle(review(), &app.client, &refresh).await?;
    assert!(store.pending()?.contains(&worker.id));
    refresh.set_project_reviews(true);
    host.handle(review(), &app.client, &refresh).await?;
    assert!(store.pending()?.is_empty());
    assert_eq!(refresh.project_reviews(), 5);
    host.handle(review(), &app.client, &refresh).await?;
    assert_eq!(refresh.project_reviews(), 5);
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
    assert!(Store::open(&root)?.pending()?.contains(id));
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
