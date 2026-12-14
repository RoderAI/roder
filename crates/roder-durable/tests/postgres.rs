#![cfg(unix)]

#[path = "postgres/scheduler.rs"]
mod scheduler;

#[cfg(feature = "s3")]
#[path = "postgres/maintenance.rs"]
mod maintenance;

use std::time::Duration;

use anyhow::Result;
use roder_api::inference::{AgentInferenceRequest, ModelSelection};
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::{TranscriptItem, UserMessage};
use roder_durable::postgres::PostgresStore;
use roder_durable::{Effect, Event, Outcome};
use serde_json::json;
use sqlx_core::{query::query, row::Row};
use sqlx_postgres::PgPoolOptions;
use uuid::Uuid;

fn request() -> AgentInferenceRequest {
    AgentInferenceRequest {
        model: ModelSelection::roder("mock", "test"),
        instructions: Default::default(),
        transcript: vec![TranscriptItem::UserMessage(UserMessage::text("look up"))],
        tools: vec![ToolSpec {
            name: "lookup".into(),
            description: "lookup".into(),
            parameters: json!({"type":"object"}),
        }],
        tool_choice: ToolChoice::Auto,
        reasoning: Default::default(),
        output: Default::default(),
        runtime: Default::default(),
        metadata: Default::default(),
    }
}

#[tokio::test]
#[ignore = "requires RODER_DURABLE_TEST_POSTGRES_URL for an empty, disposable database"]
async fn concurrent_workers_recover_and_commit_once() -> Result<()> {
    let url = std::env::var("RODER_DURABLE_TEST_POSTGRES_URL")?;
    PostgresStore::migrate(&url).await?;
    let (a, b) = tokio::try_join!(PostgresStore::connect(&url), PostgresStore::connect(&url))?;
    let db = PgPoolOptions::new().connect(&url).await?;
    let first = Uuid::new_v4().to_string();
    let second = Uuid::new_v4().to_string();
    a.start_for(&first, &first, request()).await?;
    b.start(&second, request()).await?;

    // A worker holding the oldest row must not block the whole queue.
    let mut lock = db.begin().await?;
    query("SELECT id FROM roder_durable_runs WHERE id=$1 FOR UPDATE")
        .bind(&first)
        .fetch_one(&mut *lock)
        .await?;
    let job = tokio::time::timeout(Duration::from_secs(3), b.claim(30))
        .await??
        .unwrap();
    assert_eq!(job.lease.run, second);
    lock.rollback().await?;
    b.complete(&job.lease, Event::Failed("cancel".into()))
        .await?;

    let (left, right) = tokio::try_join!(a.claim(30), b.claim(30))?;
    let old = left.xor(right).expect("exactly one claim");
    a.reserve_and_renew(&old.lease, 60).await?;
    assert_eq!(old.lease.run, first);
    a.renew(&old.lease, 60).await?;
    query("UPDATE roder_durable_runs SET ready_at=clock_timestamp() WHERE id=$1")
        .bind(&first)
        .execute(&db)
        .await?;
    assert!(a.renew(&old.lease, 60).await.is_err());
    assert!(b.claim(30).await?.is_none());
    let retry = b.claim_reconciliation(30).await?.unwrap();
    assert!(b.reserve(&retry.lease).await.is_err());
    assert_eq!(retry.lease.operation_id(), old.lease.operation_id());
    assert!(
        a.complete(&old.lease, Event::Failed("late".into()))
            .await
            .is_err()
    );
    b.complete(
        &retry.lease,
        serde_json::from_value(json!({"inference":[
            {"ToolCallCompleted":{"id":"a","name":"lookup","arguments":"{}"}},
            {"Completed":{"stop_reason":"tool_calls"}}
        ]}))?,
    )
    .await?;
    // Simulate a pending JSON row after the TEXT -> BYTEA upgrade.
    let pending = a.status(&first).await?.state;
    query("UPDATE roder_durable_runs SET state=$1 WHERE id=$2")
        .bind(serde_json::to_vec(&pending)?)
        .bind(&first)
        .execute(&db)
        .await?;
    let tool = a.claim(30).await?.unwrap();
    assert!(matches!(tool.effect, Effect::Tool(_)));
    let mut serialized = serde_json::to_value(&tool.lease)?;
    assert!(serialized.get("checkpoint").is_none());
    serialized["checkpoint"] = json!("invalid");
    let cold = serde_json::from_value(serialized)?;
    a.complete(
        &cold,
        Event::Tool {
            id: "a".into(),
            result: "found\nsecond line".into(),
            is_error: false,
        },
    )
    .await?;
    let reopened = PostgresStore::connect(&url).await?;
    let tag: i32 = query("SELECT get_byte(state,0) AS tag FROM roder_durable_runs WHERE id=$1")
        .bind(&first)
        .fetch_one(&db)
        .await?
        .try_get("tag")?;
    assert_eq!(tag, 0x10);
    let last = reopened.claim(30).await?.unwrap();
    let Effect::Infer(replay) = last.effect else {
        panic!("expected inference")
    };
    assert!(
        matches!(replay.transcript.last(), Some(TranscriptItem::ToolResult(r)) if r.result=="found\nsecond line")
    );

    // Force a ledger conflict to verify that checkpoint advancement rolls back.
    query("INSERT INTO roder_durable_transitions(run,revision,items,cpu_ns) VALUES($1,2,'[]',0)")
        .bind(&first)
        .execute(&db)
        .await?;
    assert!(
        a.complete(&last.lease, Event::Failed("rollback".into()))
            .await
            .is_err()
    );
    assert_eq!(a.status(&first).await?.revision, 2);
    query("DELETE FROM roder_durable_transitions WHERE run=$1 AND revision=2")
        .bind(&first)
        .execute(&db)
        .await?;
    let finish = || {
        serde_json::from_value(json!({"inference":[
            {"MessageDelta":{"text":"done"}},
            {"Usage":{"prompt_tokens":2,"completion_tokens":1,"total_tokens":3}},
            {"Completed":{"stop_reason":"stop"}}
        ]}))
        .unwrap()
    };
    let (left, right) = tokio::join!(
        a.complete(&last.lease, finish()),
        b.complete(&last.lease, finish())
    );
    assert_ne!(left.is_ok(), right.is_ok());
    let status = reopened.status(&first).await?;
    assert_eq!(status.revision, 3);
    assert!(matches!(
        status.state.outcome,
        Some(Outcome::Completed { .. })
    ));
    assert!(a.claim(30).await?.is_none());
    let row = query(
        "SELECT count(*) AS entries, count(usage) AS usage_entries, sum(cpu_ns)::bigint AS cpu
         FROM roder_durable_transitions t JOIN roder_durable_runs r ON r.id=t.run
         WHERE t.run=$1 AND r.tenant=$1 AND t.meter_version=2",
    )
    .bind(&first)
    .fetch_one(&db)
    .await?;
    assert_eq!(row.try_get::<i64, _>("entries")?, 3);
    assert_eq!(row.try_get::<i64, _>("usage_entries")?, 1);
    assert_eq!(row.try_get::<i64, _>("cpu")?, status.cpu_ns);
    let (x, y) = tokio::try_join!(
        a.settle_cpu(&first, "a", 1_000_000_000),
        b.settle_cpu(&first, "b", 1_000_000_000)
    )?;
    assert_eq!(x.transitions + y.transitions, 3);
    assert_eq!(x.micro_usd + y.micro_usd, status.cpu_ns);
    assert_eq!(x.transition_only_ns + y.transition_only_ns, status.cpu_ns);
    assert_eq!(x, reopened.settle_cpu(&first, "a", 1_000_000_000).await?);
    assert!(a.settle_cpu(&first, "a", 42).await.is_err());
    assert!(a.claim_batch(30, 65).await.is_err());
    let ids = [0, 1, 2].map(|i| format!("{first}-{i}"));
    assert!(
        a.start_batch_for(&first, vec![(&ids[0], request()), (&first, request())])
            .await
            .is_err()
    );
    a.start_batch_for(
        &first,
        ids.iter().map(|id| (id.as_str(), request())).collect(),
    )
    .await?;
    let batch = a.claim_batch(30, 8).await?;
    assert_eq!(batch.len(), 3);
    assert!(b.claim_batch(30, 8).await?.is_empty());
    let good = &batch[0].lease;
    let stale = &batch[1].lease;
    b.complete(stale, finish()).await?;
    assert!(
        a.complete_batch(vec![(good, finish()), (stale, finish())])
            .await
            .is_err()
    );
    assert!(
        a.complete_batch(vec![(good, finish()), (good, finish())])
            .await
            .is_err()
    );
    assert_eq!(a.status(&good.run).await?.revision, 0);
    a.complete_batch(vec![
        (good, finish()),
        (&batch[2].lease, Event::Failed("cancel".into())),
    ])
    .await?;
    assert_eq!(a.settle_cpu(&first, "batch", 1).await?.transitions, 3);
    fault_isolation(&a, &db).await?;
    Ok(())
}

fn tool_round() -> Event {
    serde_json::from_value(json!({"inference":[
        {"ToolCallCompleted":{"id":"a","name":"lookup","arguments":"{}"}},
        {"Completed":{"stop_reason":"tool_calls"}}
    ]}))
    .unwrap()
}

fn tool_result() -> Event {
    Event::Tool {
        id: "a".into(),
        result: "found\nsecond line".into(),
        is_error: false,
    }
}

async fn fault_isolation(
    store: &PostgresStore,
    db: &sqlx_core::pool::Pool<sqlx_postgres::Postgres>,
) -> Result<()> {
    let bad = Uuid::new_v4().to_string();
    let good = Uuid::new_v4().to_string();
    store
        .start_batch_for(&good, vec![(&bad, request()), (&good, request())])
        .await?;
    query("UPDATE roder_durable_runs SET state=''::bytea WHERE id=$1")
        .bind(&bad)
        .execute(db)
        .await?;
    let mut jobs = store.claim_batch(30, 2).await?;
    assert_eq!(jobs.len(), 1);
    let job = jobs.pop().unwrap();
    assert_eq!(job.lease.run, good);
    let reason: String = query("SELECT quarantine FROM roder_durable_runs WHERE id=$1")
        .bind(&bad)
        .fetch_one(db)
        .await?
        .try_get("quarantine")?;
    assert_eq!(reason, "invalid durable payload");

    // A sequence survives rollback: only the first ledger insert fails.
    sqlx_core::raw_sql::raw_sql(
        "CREATE SEQUENCE fail_once;
         CREATE FUNCTION reject_first() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             IF nextval('fail_once')=1 THEN RAISE EXCEPTION 'retry' USING ERRCODE='40001'; END IF;
             RETURN NEW;
         END $$;
         CREATE TRIGGER reject_first BEFORE INSERT ON roder_durable_transitions
             FOR EACH ROW EXECUTE FUNCTION reject_first();",
    )
    .execute(db)
    .await?;
    store.reserve(&job.lease).await?;
    store.complete(&job.lease, tool_round()).await?;
    sqlx_core::raw_sql::raw_sql(
        "DROP TRIGGER reject_first ON roder_durable_transitions;
         DROP FUNCTION reject_first(); DROP SEQUENCE fail_once;",
    )
    .execute(db)
    .await?;
    let tool = store.claim(30).await?.unwrap();
    store.complete(&tool.lease, tool_result()).await?;
    assert_eq!(store.settle_cpu(&good, "retry", 1).await?.transitions, 2);

    let limited = store
        .clone()
        .with_context_guard(|req| req.transcript.len() <= 1);
    let mut too_big = request();
    too_big.transcript.extend(request().transcript);
    assert!(limited.start("too-big", too_big).await.is_err());
    assert!(limited.claim(30).await.is_err());
    assert_eq!(
        store.quarantine_reason(&good).await?.as_deref(),
        Some("context budget exceeded")
    );
    assert!(store.claim(30).await?.is_none());
    assert!(store.release_quarantine(&good, 1).await.is_err());
    store.release_quarantine(&good, 2).await?;
    let recovered = store.claim(30).await?.unwrap();
    assert_eq!(recovered.lease.run, good);
    store
        .complete(&recovered.lease, Event::Failed("stop".into()))
        .await?;
    Ok(())
}

#[cfg(feature = "s3")]
#[tokio::test]
#[ignore = "requires a separate disposable Postgres database and S3 bucket"]
async fn s3_replay_after_restart() -> Result<()> {
    use roder_durable::payload::{AmazonS3Builder, PayloadStorage};
    let url = std::env::var("RODER_DURABLE_TEST_S3_POSTGRES_URL")?;
    let bucket = std::env::var("RODER_DURABLE_TEST_BUCKET")?;
    let storage = || PayloadStorage::s3(AmazonS3Builder::from_env().with_bucket_name(&bucket));
    PostgresStore::migrate(&url).await?;
    let db = PgPoolOptions::new().connect(&url).await?;
    let a = PostgresStore::connect(&url)
        .await?
        .with_payloads(storage()?);
    let id = Uuid::new_v4().to_string();
    let other = Uuid::new_v4().to_string();
    a.start_batch_for(&id, vec![(&id, request()), (&other, request())])
        .await?;
    let worker = a.clone();
    let mut jobs = tokio::spawn(async move { worker.claim_batch(30, 2).await }).await??;
    assert_eq!(jobs.len(), 2);
    jobs.sort_by_key(|j| j.lease.run != id);
    a.complete_batch(vec![
        (&jobs[0].lease, tool_round()),
        (&jobs[1].lease, Event::Failed("cancel".into())),
    ])
    .await?;
    let row = query(
        "SELECT request, get_byte(state,0) AS tag, items FROM roder_durable_runs r
                     JOIN roder_durable_transitions t ON t.run=r.id WHERE r.id=$1",
    )
    .bind(&id)
    .fetch_one(&db)
    .await?;
    assert_eq!(row.try_get::<i32, _>("tag")?, 0x21);
    for field in ["request", "items"] {
        assert!(row.try_get::<&str, _>(field)?.starts_with("@blob/v2/"));
    }
    drop(a);
    // An unconfigured reader must not quarantine an otherwise healthy run.
    let offline = PostgresStore::connect(&url).await?;
    assert!(offline.claim(30).await.is_err());
    assert!(offline.quarantine_reason(&id).await?.is_none());
    query("UPDATE roder_durable_runs SET ready_at=clock_timestamp() WHERE id=$1")
        .bind(&id)
        .execute(&db)
        .await?;
    let b = PostgresStore::connect(&url)
        .await?
        .with_payloads(storage()?);
    let tool = b.claim(30).await?.unwrap();
    assert!(matches!(tool.effect, Effect::Tool(_)));
    // Deterministic write failure without modifying the real bucket.
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("roder"), b"not a directory")?;
    let broken = object_store::local::LocalFileSystem::new_with_prefix(dir.path())?;
    let failed_writer = b
        .clone()
        .with_payloads(PayloadStorage::Objects(std::sync::Arc::new(broken)));
    assert!(
        failed_writer
            .complete(&tool.lease, tool_result())
            .await
            .is_err()
    );
    assert_eq!(b.status(&id).await?.revision, 1);
    let worker = b.clone();
    tokio::spawn(async move { worker.complete(&tool.lease, tool_result()).await }).await??;
    let inference = b.claim(30).await?.unwrap();
    let Effect::Infer(req) = inference.effect else {
        panic!("expected inference")
    };
    assert!(
        matches!(req.transcript.last(), Some(TranscriptItem::ToolResult(r)) if r.result == "found\nsecond line")
    );
    b.complete(&inference.lease, Event::Failed("done".into()))
        .await?;
    assert_eq!(b.status(&id).await?.revision, 3);
    assert_eq!(b.settle_cpu(&id, "batch", 1).await?.transitions, 4);
    archive_round_trip(&url, storage()?).await?;
    Ok(())
}

#[cfg(feature = "s3")]
async fn archive_round_trip(
    url: &str,
    objects: roder_durable::payload::PayloadStorage,
) -> Result<()> {
    use roder_durable::archive::ArchiveCodec::Zstd1;
    use roder_durable::payload::PayloadStorage;

    let id = Uuid::new_v4().to_string();
    let pg = PostgresStore::connect(url).await?;
    let mut input = request();
    input.metadata = json!({"extra":[false,null,{"key":"test"}]});
    pg.start_for(&id, &id, input.clone()).await?;
    assert!(pg.archive_closed(&id, &id, &objects, Zstd1).await.is_err());
    for event in [tool_round(), tool_result(), Event::Failed("closed".into())] {
        let job = pg.claim(30).await?.unwrap();
        pg.complete(&job.lease, event).await?;
    }
    let before = pg.status(&id).await?;
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("roder"), b"block writes")?;
    let broken = PayloadStorage::Objects(std::sync::Arc::new(
        object_store::local::LocalFileSystem::new_with_prefix(dir.path())?,
    ));
    assert!(pg.archive_closed(&id, &id, &broken, Zstd1).await.is_err());
    assert!(pg.fetch_archive(&id, &id, &objects).await.is_err());
    let (a, b) = tokio::try_join!(
        pg.archive_closed(&id, &id, &objects, Zstd1),
        pg.archive_closed(&id, &id, &objects, Zstd1)
    )?;
    assert_ne!(a, b);
    assert!(!pg.archive_closed(&id, &id, &objects, Zstd1).await?);
    let reopened = PostgresStore::connect(url).await?;
    assert!(
        reopened
            .fetch_archive("wrong", &id, &objects)
            .await
            .is_err()
    );
    let window = reopened.fetch_archive(&id, &id, &objects).await?;
    assert_eq!(window.request.metadata, input.metadata);
    assert_eq!(window.request.transcript.len(), 3);
    assert!(
        matches!(window.request.transcript.last(), Some(TranscriptItem::ToolResult(r)) if r.result == "found\nsecond line")
    );
    assert_eq!(window.state, before.state);
    assert_eq!(reopened.status(&id).await?.state, before.state);
    let bill = reopened.settle_cpu(&id, "after", 1).await?;
    assert_eq!((bill.transitions, bill.cpu_ns), (3, before.cpu_ns));
    assert!(reopened.claim(30).await?.is_none());
    Ok(())
}
