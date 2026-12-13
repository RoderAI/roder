#![cfg(unix)]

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
    let retry = b.claim(30).await?.unwrap();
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
    Ok(())
}
