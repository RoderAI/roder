//! Paired storage benchmark. Use a disposable PostgreSQL schema and bucket.
#[path = "storage/archive.rs"]
mod archive;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use object_store::ClientOptions;
use object_store::client::{
    HttpClient, HttpConnector, HttpError, HttpRequest, HttpResponse, HttpService, ReqwestConnector,
};
use roder_api::inference::{AgentInferenceRequest, ModelSelection};
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::{TranscriptItem, UserMessage};
use roder_durable::payload::{AmazonS3Builder, PayloadStorage};
use roder_durable::postgres::PostgresStore;
use roder_durable::{Effect, Event};
use serde_json::json;
use sqlx_core::{query::query, row::Row};
use sqlx_postgres::PgPoolOptions;
use uuid::Uuid;

#[derive(Debug, Default)]
struct Counts {
    gets: AtomicU64,
    puts: AtomicU64,
    uploaded: AtomicU64,
    downloaded: AtomicU64,
}

#[derive(Debug)]
struct Connector(Arc<Counts>);
#[derive(Debug)]
struct Client(HttpClient, Arc<Counts>);

impl HttpConnector for Connector {
    fn connect(&self, opts: &ClientOptions) -> object_store::Result<HttpClient> {
        Ok(HttpClient::new(Client(
            ReqwestConnector::default().connect(opts)?,
            self.0.clone(),
        )))
    }
}

#[async_trait::async_trait]
impl HttpService for Client {
    async fn call(&self, req: HttpRequest) -> Result<HttpResponse, HttpError> {
        let get = req.method() == "GET";
        if get {
            self.1.gets.fetch_add(1, Relaxed);
        } else if req.method() == "PUT" {
            self.1.puts.fetch_add(1, Relaxed);
            self.1.uploaded.fetch_add(
                req.headers()["content-length"]
                    .to_str()
                    .unwrap()
                    .parse()
                    .unwrap(),
                Relaxed,
            );
        }
        let response = self.0.execute(req).await?;
        if get && response.status().is_success() {
            self.1.downloaded.fetch_add(
                response.headers()["content-length"]
                    .to_str()
                    .unwrap()
                    .parse()
                    .unwrap(),
                Relaxed,
            );
        }
        Ok(response)
    }
}

#[cfg(unix)]
fn cpu() -> Result<Duration> {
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
fn cpu() -> Result<Duration> {
    anyhow::bail!("requires Unix process clock")
}

fn fixture(kib: usize, seed: &str) -> (AgentInferenceRequest, Vec<Event>) {
    let source = concat!(
        include_str!("../src/kernel.rs"),
        include_str!("../src/store.rs"),
        include_str!("../src/postgres.rs"),
        include_str!("../src/billing.rs"),
        include_str!("../src/lib.rs")
    );
    let chunk = kib * 1024 / 4;
    let text = |index: usize, n: usize| {
        let mut s = format!("Review {seed} file {index}\n");
        let mut offset = index * 4096;
        while s.len() < n {
            s.push_str(&source[source.floor_char_boundary(offset)..]);
            offset = 0;
        }
        s.truncate(s.floor_char_boundary(n));
        s
    };
    let request = AgentInferenceRequest {
        model: ModelSelection::roder("mock", "test"),
        instructions: Default::default(),
        transcript: vec![TranscriptItem::UserMessage(UserMessage::text(text(
            0,
            chunk * 2,
        )))],
        tools: vec![ToolSpec {
            name: "read".into(),
            description: "Read file".into(),
            parameters: json!({"type":"object"}),
        }],
        tool_choice: ToolChoice::Auto,
        reasoning: Default::default(),
        output: Default::default(),
        runtime: Default::default(),
        metadata: Default::default(),
    };
    let mut events = Vec::new();
    for i in 1..=2 {
        let id = format!("{seed}-{i}");
        events.push(
            serde_json::from_value(json!({"inference":[
            {"ToolCallCompleted":{"id":id,"name":"read","arguments":"{}"}},
            {"Completed":{"stop_reason":"tool_calls"}}]}))
            .unwrap(),
        );
        events.push(Event::Tool {
            id,
            result: text(i, chunk),
            is_error: false,
        });
    }
    events.push(
        serde_json::from_value(json!({"inference":[
        {"MessageDelta":{"text":"reviewed"}},{"Completed":{"stop_reason":"stop"}}]}))
        .unwrap(),
    );
    (request, events)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let url = std::env::var("RODER_DURABLE_LOAD_POSTGRES_URL")?;
    let bucket = std::env::var("RODER_DURABLE_LOAD_BUCKET")?;
    let trials: usize = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "40".into())
        .parse()?;
    ensure!((1..=1000).contains(&trials), "use 1..=1000 trials");
    PostgresStore::migrate(&url).await?;
    let db = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await?;
    ensure!(
        !query("SELECT EXISTS(SELECT FROM roder_durable_runs WHERE ready_at IS NOT NULL) busy")
            .fetch_one(&db)
            .await?
            .try_get::<bool, _>("busy")?,
        "nonempty queue"
    );
    let counts = Arc::new(Counts::default());
    let storage = PayloadStorage::s3(
        AmazonS3Builder::from_env()
            .with_bucket_name(bucket)
            .with_http_connector(Connector(counts.clone())),
    )?;
    if std::env::args().nth(2).as_deref() == Some("archive") {
        return archive::run(&url, &db, trials, storage, counts).await;
    }
    println!(
        "kib,trial,backend,resume_us,cpu_us,wall_us,pg_bytes,gets,puts,uploaded,downloaded,kernel_ns"
    );
    for kib in [32, 128, 512, 1024, 2048, 3072] {
        // These synthetic fixtures deliberately exercise payloads above the default byte guard.
        let pg = PostgresStore::connect(&url)
            .await?
            .with_context_guard(|r| r.transcript.len() <= 5);
        let s3 = pg.clone().with_payloads(storage.clone());
        for trial in 0..=trials {
            let seed = Uuid::new_v4().to_string();
            let mut order = [("pg", &pg), ("s3", &s3)];
            if trial % 2 == 1 {
                order.reverse();
            }
            for (backend, store) in order {
                let id = format!("{backend}-{seed}");
                let (request, events) = fixture(kib, &seed);
                let mut resume = Duration::ZERO;
                let before = cpu()?;
                let started = Instant::now();
                store.start(&id, request).await?;
                for (rev, event) in events.into_iter().enumerate() {
                    let claim = Instant::now();
                    let job = store.claim(120).await?.unwrap();
                    if rev == 4 {
                        resume = claim.elapsed();
                        let Effect::Infer(r) = &job.effect else {
                            anyhow::bail!("expected replay")
                        };
                        ensure!(
                            r.transcript.len() == 5
                                && matches!(r.transcript.last(),
                            Some(TranscriptItem::ToolResult(t)) if t.result.len() == kib * 256 && t.result.contains(&seed)),
                            "incorrect replay"
                        );
                    }
                    ensure!(
                        job.lease.run == id && job.lease.revision == rev as i64,
                        "unexpected lease"
                    );
                    store.reserve_and_renew(&job.lease, 120).await?;
                    store.complete(&job.lease, event).await?;
                }
                let wall = started.elapsed();
                let cpu_time = cpu()? - before;
                let row = query("SELECT pg_column_size(request)+pg_column_size(state)+sum(pg_column_size(items)) AS bytes,
                    sum(cpu_ns)::bigint AS cpu FROM roder_durable_runs r JOIN roder_durable_transitions t ON t.run=r.id
                    WHERE r.id=$1 AND r.revision=5 AND ready_at IS NULL GROUP BY r.id HAVING count(*)=5")
                    .bind(&id).fetch_one(&db).await?;
                let take = |v: &AtomicU64| v.swap(0, Relaxed);
                let (gets, puts, up, down) = (
                    take(&counts.gets),
                    take(&counts.puts),
                    take(&counts.uploaded),
                    take(&counts.downloaded),
                );
                if trial > 0 {
                    println!(
                        "{kib},{trial},{backend},{},{},{},{},{gets},{puts},{up},{down},{}",
                        resume.as_micros(),
                        cpu_time.as_micros(),
                        wall.as_micros(),
                        row.try_get::<i64, _>("bytes")?,
                        row.try_get::<i64, _>("cpu")?
                    );
                }
            }
        }
    }
    Ok(())
}
