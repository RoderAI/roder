//! Run only against a dedicated disposable database. See BENCHMARK.md.
use std::collections::HashSet;
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use futures::{StreamExt, TryStreamExt, future::join_all, stream};
use roder_api::inference::{AgentInferenceRequest, ModelSelection};
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::{TranscriptItem, UserMessage};
use roder_durable::postgres::PostgresStore;
use roder_durable::{Effect, Event, Outcome};
use serde_json::json;
use sqlx_core::query::query;
use sqlx_postgres::PgPoolOptions;
use tokio::sync::Barrier;
use uuid::Uuid;

const AGENTS: usize = 2048;
const IN_FLIGHT: usize = 16;

#[cfg(unix)]
fn os_cpu() -> Result<(Duration, Duration)> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: the OS writes the output on success; read only the CPU fields.
    let usage = unsafe {
        if libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        usage.assume_init()
    };
    let duration =
        |t: libc::timeval| -> Result<Duration> {
            Ok(Duration::from_secs(t.tv_sec.try_into()?)
                + Duration::from_micros(t.tv_usec.try_into()?))
        };
    Ok((duration(usage.ru_utime)?, duration(usage.ru_stime)?))
}

#[cfg(unix)]
fn process_cpu() -> Result<Duration> {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: ts is writable for the duration of the call.
    if unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut ts) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(Duration::new(ts.tv_sec.try_into()?, ts.tv_nsec.try_into()?))
}

#[cfg(not(unix))]
fn process_cpu() -> Result<Duration> {
    anyhow::bail!("CPU accounting requires Unix")
}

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

fn response(revision: i64) -> Result<Event> {
    Ok(serde_json::from_value(match revision {
        0 => json!({"inference":[
            {"ToolCallCompleted":{"id":"a","name":"lookup","arguments":"{}"}},
            {"Completed":{"stop_reason":"tool_calls"}}
        ]}),
        1 => json!({"tool":{"id":"a","result":"found","is_error":false}}),
        _ => json!({"inference":[
            {"MessageDelta":{"text":"found"}},
            {"Completed":{"stop_reason":"stop"}}
        ]}),
    })?)
}

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    let url = std::env::var("RODER_DURABLE_LOAD_POSTGRES_URL")?;
    let batch = std::env::args()
        .nth(1)
        .map(|v| v.parse::<usize>())
        .transpose()?
        .unwrap_or(1);
    ensure!(
        (1..=64).contains(&batch) && AGENTS.is_multiple_of(batch),
        "batch must divide {AGENTS} and be 1..=64"
    );
    PostgresStore::migrate(&url).await?;
    let store = PostgresStore::connect(&url).await?;
    let check = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await?;
    ensure!(
        query("SELECT 1 FROM roder_durable_runs WHERE ready_at IS NOT NULL LIMIT 1")
            .fetch_optional(&check)
            .await?
            .is_none(),
        "benchmark requires a dedicated idle queue"
    );
    check.close().await;

    let tenant = format!("load-{}", Uuid::new_v4());
    let ids: HashSet<_> = (0..AGENTS).map(|n| format!("{tenant}-{n}")).collect();
    println!("tenant={tenant} agents={AGENTS} in_flight={IN_FLIGHT} batch={batch}");
    #[cfg(unix)]
    let (user_start, system_start) = os_cpu()?;
    let start = Instant::now();
    let cpu = process_cpu()?;
    stream::iter(ids.iter().map(String::as_str))
        .chunks(batch)
        .map(|ids| {
            store.start_batch_for(&tenant, ids.into_iter().map(|id| (id, request())).collect())
        })
        .buffer_unordered(IN_FLIGHT)
        .try_collect::<Vec<_>>()
        .await?;
    println!(
        "enqueue={:?} cpu={:?}",
        start.elapsed(),
        process_cpu()? - cpu
    );

    let mut waits = Duration::ZERO;
    let mut wait_cpu = Duration::ZERO;
    for (revision, delay) in [(0, 1000), (1, 100), (2, 1000)] {
        let ids = &ids;
        let phase = Instant::now();
        let phase_cpu = process_cpu()?;
        let leases = stream::iter(0..AGENTS/batch)
            .map(|_| store.claim_batch(120,batch))
            .buffer_unordered(IN_FLIGHT)
            .map_ok(|jobs|stream::iter(jobs.into_iter().map(Ok::<_,anyhow::Error>)))
            .try_flatten()
            .and_then(|job| async move {
                ensure!(job.lease.revision == revision && ids.contains(&job.lease.run));
                match (revision, job.effect) {
                    (0, Effect::Infer(r)) => ensure!(r.transcript.len() == 1),
                    (1, Effect::Tool(t)) => ensure!(t.name == "lookup" && t.id == "a"),
                    (2, Effect::Infer(r)) => ensure!(matches!(
                        r.transcript.last(), Some(TranscriptItem::ToolResult(t)) if t.result == "found"
                    )),
                    _ => anyhow::bail!("unexpected effect"),
                }
                Ok::<_, anyhow::Error>(job.lease)
            })
            .try_collect::<Vec<_>>()
            .await?;
        ensure!(leases.iter().map(|l| &l.run).collect::<HashSet<_>>().len() == AGENTS);
        println!(
            "claim[{revision}]={:?} cpu={:?}",
            phase.elapsed(),
            process_cpu()? - phase_cpu
        );

        // Retain leases only; no requests, DB connections or per-agent threads.
        let barrier = Barrier::new(AGENTS);
        let wait_start = Instant::now();
        let before = process_cpu()?;
        let resumed = join_all(leases.into_iter().map(|lease| async {
            barrier.wait().await;
            tokio::time::sleep(Duration::from_millis(delay)).await;
            lease
        }))
        .await;
        wait_cpu += process_cpu()? - before;
        waits += wait_start.elapsed();

        let phase = Instant::now();
        let phase_cpu = process_cpu()?;
        stream::iter(resumed.chunks(batch))
            .map(|leases| async {
                let jobs = leases
                    .iter()
                    .map(|lease| Ok((lease, response(revision)?)))
                    .collect::<Result<Vec<_>>>()?;
                store.complete_batch(jobs).await
            })
            .buffer_unordered(IN_FLIGHT)
            .try_collect::<Vec<_>>()
            .await?;
        println!(
            "complete[{revision}]={:?} cpu={:?}",
            phase.elapsed(),
            process_cpu()? - phase_cpu
        );
    }
    let elapsed = start.elapsed();
    let process = process_cpu()? - cpu;
    #[cfg(unix)]
    {
        let (user, system) = os_cpu()?;
        println!(
            "process_user={:?} process_system={:?}",
            user - user_start,
            system - system_start
        );
    }
    // Exclude independent status reads from the measured interval.
    let statuses = stream::iter(&ids)
        .map(|id| store.status(id))
        .buffer_unordered(IN_FLIGHT)
        .try_collect::<Vec<_>>()
        .await?;
    let mut customer_ns = 0;
    for status in statuses {
        ensure!(status.revision == 3 && status.state.round == 2);
        ensure!(
            matches!(status.state.outcome, Some(Outcome::Completed { text, .. }) if text=="found")
        );
        customer_ns += u64::try_from(status.cpu_ns)?;
    }
    let customer = Duration::from_nanos(customer_ns);
    ensure!(customer > Duration::ZERO);
    let transitions = AGENTS * 3;
    println!("wall={elapsed:?} process_cpu={process:?} customer_cpu={customer:?}");
    println!("wait_wall={waits:?} wait_process_cpu={wait_cpu:?}");
    println!(
        "transitions={transitions} transitions/s={:.1} non_wait_transitions/s={:.1}",
        transitions as f64 / elapsed.as_secs_f64(),
        transitions as f64 / (elapsed - waits).as_secs_f64()
    );
    Ok(())
}
