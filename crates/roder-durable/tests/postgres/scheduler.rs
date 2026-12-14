use super::*;
use roder_durable::postgres::TenantLimits;
use roder_durable::profile::measure;
use tokio::time::{sleep, timeout};

#[tokio::test]
#[ignore = "requires RODER_DURABLE_TEST_SCHEDULER_URL for an empty, disposable database"]
async fn admission_fairness_wakeup_and_accounting() -> Result<()> {
    let url = std::env::var("RODER_DURABLE_TEST_SCHEDULER_URL")?;
    PostgresStore::migrate(&url).await?;
    let a = PostgresStore::connect(&url).await?;
    let b = PostgresStore::connect(&url).await?;
    let mut dispatcher = a.listen().await?;
    let limits = TenantLimits {
        concurrency: Some(1),
        max_open: Some(2),
        cpu_budget_ns: Some(1),
    };
    a.set_limits("a", limits).await?;
    let error = a
        .start_batch_for(
            "a",
            vec![("a1", request()), ("a2", request()), ("a3", request())],
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("open run limit"));
    assert!(a.claim(30).await?.is_none());
    let (mut jobs, ()) = tokio::try_join!(
        async { timeout(Duration::from_secs(3), dispatcher.claim_when_ready(30, 8)).await? },
        async {
            sleep(Duration::from_millis(100)).await;
            b.start_batch_for("a", vec![("a1", request()), ("a2", request())])
                .await
        }
    )?;
    assert_eq!(jobs.len(), 1);
    assert!(b.claim(30).await?.is_none());
    let job = jobs.pop().unwrap();
    assert_eq!(job.tenant, "a");
    let (outcome, profile) = measure(async {
        sleep(Duration::from_millis(50)).await;
        a.complete(&job.lease, Event::Failed("done".into())).await
    })
    .await;
    outcome?;
    let profile = profile.unwrap();
    let spent = a.status(&job.lease.run).await?.cpu_ns;
    assert!(spent > 0);
    assert_eq!(profile.transition_cpu.as_nanos(), spent as u128);
    assert!(profile.suspended >= Duration::from_millis(40));
    assert!(profile.platform_cpu > Duration::ZERO);
    // Upgrade the original global queue without resetting tenant spend.
    let db = PgPoolOptions::new().connect(&url).await?;
    query("CREATE INDEX IF NOT EXISTS roder_durable_ready ON roder_durable_runs(ready_at,id) WHERE ready_at IS NOT NULL")
        .execute(&db).await?;
    PostgresStore::migrate(&url).await?;
    let indexes = query("SELECT to_regclass('roder_durable_ready') IS NULL AND to_regclass('roder_due') IS NOT NULL AS tenant_only")
        .fetch_one(&db).await?;
    assert!(indexes.try_get::<bool, _>("tenant_only")?);
    assert!(b.claim(30).await?.is_none());
    assert_eq!(
        b.set_limits(
            "a",
            TenantLimits {
                cpu_budget_ns: None,
                ..limits
            }
        )
        .await?,
        spent
    );
    b.start_for("a", "a3", request()).await?;
    let (x, y) = tokio::try_join!(a.claim(30), b.claim(30))?;
    let only = x.xor(y).expect("one lease across both workers");
    a.complete(&only.lease, Event::Failed("done".into()))
        .await?;
    b.start_for("b", "b1", request()).await?;
    b.start_for("b", "b2", request()).await?;
    let next = a.claim(30).await?.unwrap();
    assert_eq!(next.lease.run, "b1");
    let last = b.claim(1).await?.unwrap();
    assert_eq!(last.lease.run, "a3");
    let other = a.claim(30).await?.unwrap();
    assert_eq!(other.lease.run, "b2");
    // No additional writes: expiry alone must wake the idle dispatcher.
    let mut quiet = b.listen().await?;
    let retry = timeout(Duration::from_secs(3), quiet.claim_when_ready(30, 1)).await??;
    assert_eq!(retry[0].lease.run, last.lease.run);
    assert!(a.renew(&last.lease, 30).await.is_err());
    let cap = TenantLimits {
        max_open: Some(1),
        ..Default::default()
    };
    a.set_limits("c", cap).await?;
    let (x, y) = tokio::join!(
        a.start_for("c", "c1", request()),
        b.start_for("c", "c2", request())
    );
    assert_ne!(x.is_ok(), y.is_ok());
    // Another tenant's admission transaction must not block an eligible queue.
    let mut lock = db.begin().await?;
    query("SELECT tenant FROM roder_tenants WHERE tenant='c' FOR UPDATE")
        .execute(&mut *lock)
        .await?;
    a.start_for("d", "d1", request()).await?;
    let free = timeout(Duration::from_secs(2), b.claim(30))
        .await??
        .unwrap();
    assert_eq!(free.tenant, "d");
    lock.rollback().await?;
    a.complete(&free.lease, Event::Failed("done".into()))
        .await?;
    let remaining = a.claim(30).await?.unwrap();
    a.complete(&remaining.lease, Event::Failed("done".into()))
        .await?;
    queued_completions(&a, &db).await?;
    Ok(())
}

async fn queued_completions(
    store: &PostgresStore,
    db: &sqlx_core::pool::Pool<sqlx_postgres::Postgres>,
) -> Result<()> {
    let writer = store.clone().with_completion_queue();
    store
        .start_batch_for(
            "e",
            vec![
                ("e1", request()),
                ("e2", request()),
                ("e3", request()),
                ("e4", request()),
            ],
        )
        .await?;
    let jobs = store.claim_batch(30, 4).await?;
    assert_eq!(jobs.len(), 4);
    let finish = || Event::Failed("done".into());
    let clone = writer.clone();
    tokio::try_join!(
        writer.complete(&jobs[0].lease, finish()),
        clone.complete(&jobs[1].lease, finish())
    )?;
    let row=query("SELECT count(*) AS n,count(DISTINCT commit_id) AS commits FROM roder_durable_transitions WHERE run=$1 OR run=$2")
        .bind(&jobs[0].lease.run).bind(&jobs[1].lease.run).fetch_one(db).await?;
    assert_eq!(row.try_get::<i64, _>("n")?, 2);
    assert_eq!(row.try_get::<i64, _>("commits")?, 1);
    // One stale result cannot lose another caller's valid result.
    let (stale, ok) = tokio::join!(
        writer.complete(&jobs[0].lease, finish()),
        writer.complete(&jobs[2].lease, finish())
    );
    assert!(stale.unwrap_err().to_string().contains("stale lease"));
    ok?;
    timeout(
        Duration::from_secs(2),
        writer.complete(&jobs[3].lease, finish()),
    )
    .await??;
    let receipt = store.settle_cpu("e", "queued", 1).await?;
    assert_eq!(receipt.transitions, 4);
    assert_eq!(
        store.set_limits("e", TenantLimits::default()).await?,
        receipt.cpu_ns
    );
    Ok(())
}
