#![cfg(unix)]

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use roder_api::extension::ExtensionRegistryBuilder;
use roder_api::inference::*;
use roder_core::{Runtime, RuntimeConfig};
use roder_durable::{Outcome, Store};
use roder_durable_worker::{Queue, Target};

struct Provider;

#[async_trait::async_trait]
impl InferenceEngine for Provider {
    fn id(&self) -> String {
        "mock".into()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(&self, _: InferenceProviderContext<'_>) -> Result<Vec<ModelDescriptor>> {
        Ok(vec![])
    }

    async fn stream_turn(
        &self,
        context: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> Result<InferenceEventStream> {
        assert_eq!(context.turn_id, "run");
        assert!(context.tool_executor.is_none());
        assert!(request.tools.is_empty());
        Ok(Box::pin(futures::stream::iter([
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: "done".into(),
                phase: None,
            })),
            Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("stop".into()),
                provider_response_id: None,
            })),
        ])))
    }
}

async fn target() -> Result<Target> {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(Provider));
    let runtime = Arc::new(Runtime::new(builder.build()?, RuntimeConfig::default())?);
    runtime.set_allow_local_workspaces(false);
    let thread = runtime.create_thread(None).await?.thread_id;
    Ok(Target {
        runtime,
        thread,
        turn: "run".into(),
        model: ModelSelection::roder("mock", "mock"),
        runner: None,
        tools: Default::default(),
    })
}

#[tokio::test]
async fn bounded_claim_returns_only_ready_turns() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let queue = Queue::Sqlite(dir.path().join("batch.db"));
    let mut target = target().await?;
    for id in ["one", "two", "three"] {
        target.turn = id.into();
        target
            .start(&queue, "tenant".into(), "hello".into())
            .await?;
    }
    assert!(queue.claim_batch(0).await.is_err());
    assert!(queue.claim_batch(65).await.is_err());
    let mut jobs = queue.claim_batch(2).await?;
    assert_eq!(jobs.len(), 2);
    jobs.extend(queue.claim_batch(2).await?);
    let mut ids: Vec<_> = jobs.iter().map(|job| job.run()).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["one", "three", "two"]);
    assert!(queue.claim().await?.is_none());
    Ok(())
}

#[tokio::test]
async fn dispatches_through_registered_provider() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("worker.db");
    let queue = Queue::Sqlite(db.clone());
    let target = target().await?;
    target
        .start(&queue, "tenant".into(), "hello".into())
        .await?;
    let job = queue.claim().await?.unwrap();
    assert_eq!(job.run(), "run");
    assert_eq!(job.tenant(), "tenant");
    assert_eq!(job.operation_id(), "run:0");
    job.dispatch(&target, Duration::from_secs(5)).await?;
    assert!(queue.claim().await?.is_none());
    assert!(matches!(
        Store::open(db)?.status("run")?.state.outcome,
        Some(Outcome::Completed { text, .. }) if text == "done"
    ));
    Ok(())
}

#[tokio::test]
async fn rejects_reserved_operation_before_contacting_provider() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("worker.db");
    let queue = Queue::Sqlite(db.clone());
    let mut target = target().await?;
    // Provider asserts a different turn ID, so any call would panic.
    target.turn = "duplicate".into();
    target
        .start(&queue, "tenant".into(), "hello".into())
        .await?;
    {
        let mut store = Store::open(&db)?;
        let claimed = store.claim(1)?.unwrap();
        store.reserve(&claimed.lease)?;
    }
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let job = queue.claim().await?.unwrap();
    assert_eq!(job.operation_id(), "duplicate:0");
    let error = job
        .dispatch(&target, Duration::from_secs(1))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("already reserved"));
    assert_eq!(Store::open(db)?.status("duplicate")?.revision, 0);
    Ok(())
}

#[tokio::test]
async fn fails_closed_on_missing_runner_and_model_drift() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let queue = Queue::Sqlite(dir.path().join("worker.db"));
    let mut target = target().await?;
    target.tools.insert("read_file".into());
    assert!(
        target
            .start(&queue, "tenant".into(), "hello".into())
            .await
            .is_err()
    );
    target.tools.clear();
    target
        .start(&queue, "tenant".into(), "hello".into())
        .await?;
    target.model.provider = "other".into();
    let job = queue.claim().await?.unwrap();
    let error = job
        .dispatch(&target, Duration::from_secs(1))
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "unexpected model");
    Ok(())
}
