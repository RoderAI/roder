use std::io::Write;
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use futures::{StreamExt, TryStreamExt, stream};
use roder_durable::postgres::{PostgresStore, TenantLimits};
use roder_durable::{Effect, Lease};
use sqlx_core::{pool::Pool, query::query, row::Row};
use sqlx_postgres::{PgPoolOptions, Postgres};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::time::{sleep, timeout};

use crate::fixture::{request, response};

const TENANTS: usize = 8;
const BATCH: usize = 32;
const WORKERS: usize = 4;
const CAP: i32 = 64;

fn usage(children: bool) -> Result<(f64, f64)> {
    let who = if children {
        libc::RUSAGE_CHILDREN
    } else {
        libc::RUSAGE_SELF
    };
    let mut out = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: read the output only on successful initialization by getrusage.
    let r = unsafe {
        if libc::getrusage(who, out.as_mut_ptr()) != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        out.assume_init()
    };
    let secs = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
    let unit = if cfg!(target_os = "macos") { 1. } else { 1024. };
    Ok((
        secs(r.ru_utime) + secs(r.ru_stime),
        r.ru_maxrss as f64 * unit / 1048576.,
    ))
}

async fn seed(url: &str, db: &Pool<Postgres>, store: &PostgresStore, n: usize) -> Result<()> {
    ensure!(
        query("SELECT to_regclass('roder_durable_runs') IS NULL AS fresh")
            .fetch_one(db)
            .await?
            .try_get::<bool, _>("fresh")?,
        "use a fresh database"
    );
    PostgresStore::migrate(url).await?;
    let per = n / TENANTS;
    stream::iter(0..TENANTS)
        .map(|t| async move {
            let tenant = format!("tenant-{t}");
            store
                .set_limits(
                    &tenant,
                    TenantLimits {
                        concurrency: Some(CAP),
                        ..Default::default()
                    },
                )
                .await?;
            for start in (0..per).step_by(64) {
                let ids: Vec<_> = (start..(start + 64).min(per))
                    .map(|i| format!("{tenant}-{i}"))
                    .collect();
                store
                    .start_batch_for(
                        &tenant,
                        ids.iter().map(|id| (id.as_str(), request())).collect(),
                    )
                    .await?;
            }
            Ok::<_, anyhow::Error>(())
        })
        .buffer_unordered(TENANTS)
        .try_collect::<Vec<_>>()
        .await?;
    let paused = query(
        "UPDATE roder_durable_runs SET ready_at=statement_timestamp()+interval '1 day'
        WHERE token IS NULL AND revision=0",
    )
    .execute(db)
    .await?;
    ensure!(paused.rows_affected() == n as u64);
    query("ANALYZE roder_durable_runs").execute(db).await?;
    Ok(())
}

async fn worker(db: &Pool<Postgres>, store: &PostgresStore, victim: bool) -> Result<()> {
    let mode = std::env::var("RODER_DURABLE_LOAD_COMPLETION").unwrap_or_else(|_| "batch".into());
    let store = match mode.as_str() {
        "queued" => store.clone().with_completion_queue(),
        "batch" | "direct" => store.clone(),
        _ => anyhow::bail!("expected batch, direct or queued"),
    };
    let mut ready = store.listen().await?;
    let mut total = 0;
    let mut first = true;
    loop {
        let claim = ready.claim_when_ready(if victim { 2 } else { 60 }, BATCH);
        tokio::pin!(claim);
        if first {
            let cpu = usage(false)?.0;
            tokio::select! {
                _ = sleep(Duration::from_secs(4)) => {}
                result = &mut claim => { result?; anyhow::bail!("work arrived before wake"); }
            }
            let (after, rss) = usage(false)?;
            println!(
                "idle_cpu_ms={:.3} idle_peak_mib={rss:.2}",
                (after - cpu) * 1000.
            );
            std::io::stdout().flush()?;
            first = false;
        }
        let jobs = loop {
            tokio::select! {
                result=&mut claim => break result?,
                _=sleep(Duration::from_secs(1)) => {
                    if query("SELECT 1 FROM roder_durable_runs WHERE closed_at IS NULL LIMIT 1")
                        .fetch_optional(db).await?.is_none() {
                        let (cpu,rss)=usage(false)?;
                        println!("committed={total} cpu_s={cpu:.6} peak_mib={rss:.2}");
                        return Ok(());
                    }
                }
            }
        };
        if victim {
            ensure!(jobs.len() == BATCH);
            store.reserve(&jobs[0].lease).await?;
            println!("{}", serde_json::to_string(&jobs[0].lease)?);
            std::io::stdout().flush()?;
            std::future::pending::<()>().await;
        }
        let mut batch = Vec::new();
        for job in &jobs {
            ensure!(job.tenant == jobs[0].tenant);
            ensure!(matches!(
                (&job.effect, job.lease.revision),
                (Effect::Infer(_), 0 | 2) | (Effect::Tool(_), 1)
            ));
            batch.push((&job.lease, response(job.lease.revision)?));
        }
        if mode == "batch" {
            store.complete_batch(batch).await?;
        } else {
            futures::future::try_join_all(
                batch
                    .into_iter()
                    .map(|(lease, event)| store.complete(lease, event)),
            )
            .await?;
        }
        total += jobs.len();
    }
}

async fn verify(db: &Pool<Postgres>, n: usize) -> Result<i64> {
    let rows = query(
        "WITH per_run AS (
        SELECT r.tenant,r.id,r.closed_at,count(t.run) AS entries,sum(t.cpu_ns) AS cpu
        FROM roder_durable_runs r LEFT JOIN roder_durable_transitions t ON t.run=r.id
        WHERE r.closed_at IS NOT NULL AND r.revision=3 AND r.quarantine IS NULL
        GROUP BY r.id)
        SELECT tenant,spent,count(*) AS finished,sum(cpu)::bigint AS cpu,
          extract(epoch FROM max(closed_at))::float8 AS last
        FROM per_run JOIN roder_tenants USING(tenant) WHERE entries=3
        GROUP BY tenant,spent",
    )
    .fetch_all(db)
    .await?;
    ensure!(rows.len() == TENANTS);
    let mut cpu = 0;
    let mut earliest = f64::INFINITY;
    let mut latest = 0_f64;
    for row in rows {
        ensure!(row.try_get::<i64, _>("finished")? == (n / TENANTS) as i64);
        let spent = row.try_get::<i64, _>("spent")?;
        ensure!(spent == row.try_get::<i64, _>("cpu")?);
        cpu += spent;
        let end = row.try_get::<f64, _>("last")?;
        earliest = earliest.min(end);
        latest = latest.max(end);
    }
    println!("tenant_finish_spread_s={:.3}", latest - earliest);
    Ok(cpu)
}

pub async fn run() -> Result<()> {
    let url = std::env::var("RODER_DURABLE_LOAD_POSTGRES_URL")?;
    let db = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await?;
    ensure!(
        query("SELECT starts_with(current_database(),'rd_scale_') AS disposable")
            .fetch_one(&db)
            .await?
            .try_get::<bool, _>("disposable")?,
        "require rd_scale_* database"
    );
    let store = PostgresStore::connect(&url).await?;
    let arg = std::env::args()
        .nth(1)
        .context("pass agent count, e.g. 100000")?;
    if matches!(arg.as_str(), "worker" | "victim") {
        return worker(&db, &store, arg == "victim").await;
    }
    let n = arg.parse::<usize>()?;
    ensure!((1024..=1_000_000).contains(&n) && n.is_multiple_of(TENANTS));
    let price = std::env::args()
        .nth(2)
        .context("pass assumed USD per CPU-hour")?
        .parse::<f64>()?;
    ensure!(price.is_finite() && price >= 0.);
    let start = Instant::now();
    seed(&url, &db, &store, n).await?;
    println!("suspended={n} seed_s={:.3}", start.elapsed().as_secs_f64());
    let mut workers = Vec::new();
    for id in 0..=WORKERS {
        let mut child = Command::new(std::env::current_exe()?)
            .arg(if id == WORKERS { "victim" } else { "worker" })
            .kill_on_drop(true)
            .stdout(Stdio::piped())
            .spawn()?;
        let lines = BufReader::new(child.stdout.take().context("stdout")?).lines();
        workers.push((child, lines));
    }
    for (_, lines) in &mut workers {
        println!("{}", lines.next_line().await?.context("worker not ready")?);
    }
    let start = Instant::now();
    let awake = query(
        "UPDATE roder_durable_runs SET ready_at=statement_timestamp()
        WHERE ready_at>statement_timestamp() AND token IS NULL",
    )
    .execute(&db)
    .await?;
    ensure!(awake.rows_affected() == n as u64);
    let (mut victim, mut lines) = workers.pop().context("victim")?;
    let stale: Lease = serde_json::from_str(
        &timeout(Duration::from_secs(15), lines.next_line())
            .await??
            .context("victim failed to reserve")?,
    )?;
    victim.kill().await?;
    let killed = Instant::now();
    let mut peak = 0;
    let mut recovered = false;
    loop {
        if !recovered && let Some(job) = store.claim_reconciliation(60).await? {
            ensure!(stale.operation_id() == job.lease.operation_id());
            ensure!(
                store
                    .reserve(&job.lease)
                    .await
                    .unwrap_err()
                    .to_string()
                    .contains("already reserved")
            );
            ensure!(
                store
                    .complete(&stale, response(stale.revision)?)
                    .await
                    .unwrap_err()
                    .to_string()
                    == "stale lease"
            );
            store
                .complete(&job.lease, response(job.lease.revision)?)
                .await?;
            recovered = true;
            println!("kill_to_reconcile_s={:.3}", killed.elapsed().as_secs_f64());
        }
        let row = query(
            "SELECT coalesce(max(active),0) AS peak,
            EXISTS(SELECT FROM roder_durable_runs WHERE closed_at IS NULL) AS pending
            FROM (SELECT count(*) AS active FROM roder_durable_runs
              WHERE token IS NOT NULL AND ready_at>statement_timestamp() GROUP BY tenant) t",
        )
        .fetch_one(&db)
        .await?;
        peak = peak.max(row.try_get::<i64, _>("peak")?);
        ensure!(peak <= i64::from(CAP));
        if !row.try_get::<bool, _>("pending")? {
            break;
        }
        for (child, _) in &mut workers {
            if let Some(status) = child.try_wait()? {
                ensure!(status.success(), "worker failed: {status}");
            }
        }
        sleep(Duration::from_millis(100)).await;
    }
    let wall = start.elapsed().as_secs_f64();
    ensure!(recovered);
    for (mut child, mut lines) in workers {
        ensure!(child.wait().await?.success());
        println!("{}", lines.next_line().await?.context("missing report")?);
    }
    let cpu = usage(true)?.0;
    let ns = verify(&db, n).await?;
    println!("coordinator_cpu_s={:.6}", usage(false)?.0);
    let count = n * 3;
    let cost = cpu / 3600. * price * 1e6 / count as f64;
    println!(
        "transitions={count} wall_s={wall:.3} transitions_s={:.1} sampled_peak={peak} worker_cpu_s={cpu:.6} ledger_ns={ns} usd_cpu_hour={price} worker_usd_million={cost:.6}",
        count as f64 / wall
    );
    Ok(())
}
