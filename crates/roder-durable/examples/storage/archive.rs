use std::fmt::Write;

use roder_durable::archive::ArchiveCodec;
use sqlx_core::pool::Pool;
use sqlx_postgres::Postgres;

use super::*;

// Unique identifiers and variable numeric fields avoid the unrealistically
// high compression ratio of the repeated source fixture on large inputs.
fn trace(size: usize, seed: &str, file: usize) -> String {
    let mut out = String::with_capacity(size + 160);
    let mut n = u64::from_str_radix(&seed[..8], 16).unwrap() + file as u64;
    while out.len() < size {
        n = n.wrapping_mul(6364136223846793005).wrapping_add(1);
        writeln!(
            out,
            "task={seed} file={file} offset={} span={n:016x} elapsed_us={} records={}",
            out.len(),
            n % 100000,
            n >> 32
        )
        .unwrap();
    }
    out.truncate(size);
    out
}

pub(super) async fn run(
    url: &str,
    db: &Pool<Postgres>,
    trials: usize,
    storage: PayloadStorage,
    counts: Arc<Counts>,
) -> Result<()> {
    let pg = PostgresStore::connect(url)
        .await?
        .with_context_guard(|r| r.transcript.len() <= 5);
    println!(
        "fixture,kib,trial,codec,inline_bytes,remaining_bytes,uploaded,puts,gets,archive_cpu_us,archive_wall_us,fetch_cpu_us,fetch_wall_us"
    );
    for kind in ["source", "trace"] {
        for kib in [32, 128, 512, 1024, 2048, 3072] {
            for trial in 0..=trials {
                let seed = Uuid::new_v4().to_string();
                let mut order = [
                    ("raw", ArchiveCodec::Postcard),
                    ("z1", ArchiveCodec::Zstd1),
                    ("z3", ArchiveCodec::Zstd3),
                ];
                order.rotate_left(trial % 3);
                for (name, codec) in order {
                    let id = format!("{name}-{seed}");
                    let (mut request, mut events) = fixture(kib, &seed);
                    if kind == "trace" {
                        request.transcript[0] = TranscriptItem::UserMessage(UserMessage::text(
                            trace(kib * 512, &seed, 0),
                        ));
                        for (i, event) in events.iter_mut().enumerate() {
                            if let Event::Tool { result, .. } = event {
                                *result = trace(kib * 256, &seed, i);
                            }
                        }
                    }
                    pg.start(&id, request).await?;
                    for event in events {
                        let job = pg.claim(120).await?.unwrap();
                        ensure!(job.lease.run == id, "unexpected lease");
                        pg.reserve_and_renew(&job.lease, 120).await?;
                        pg.complete(&job.lease, event).await?;
                    }
                    let size = || async {
                        Ok::<i64,anyhow::Error>(query("SELECT pg_column_size(request)+pg_column_size(state)
                             +coalesce(pg_column_size(archive_ref),0)+sum(pg_column_size(items)) AS bytes
                             FROM roder_durable_runs r JOIN roder_durable_transitions t ON t.run=r.id
                             WHERE r.id=$1 GROUP BY r.id HAVING count(*)=5")
                            .bind(&id).fetch_one(db).await?.try_get("bytes")?)
                    };
                    let inline = size().await?;
                    let before = cpu()?;
                    let start = Instant::now();
                    ensure!(
                        pg.archive_closed("default", &id, &storage, codec).await?,
                        "already archived"
                    );
                    let write_wall = start.elapsed();
                    let write_cpu = cpu()? - before;
                    let remaining = size().await?;
                    let before = cpu()?;
                    let start = Instant::now();
                    let window = pg.fetch_archive("default", &id, &storage).await?;
                    let read_wall = start.elapsed();
                    let read_cpu = cpu()? - before;
                    ensure!(
                        window.request.transcript.len() == 6
                            && matches!(&window.request.transcript[4], TranscriptItem::ToolResult(t)
                            if t.result.len()==kib*256 && t.result.contains(&seed))
                            && window.state == pg.status(&id).await?.state,
                        "incorrect archive"
                    );
                    let take = |v: &AtomicU64| v.swap(0, Relaxed);
                    let (gets, puts, up, down) = (
                        take(&counts.gets),
                        take(&counts.puts),
                        take(&counts.uploaded),
                        take(&counts.downloaded),
                    );
                    ensure!(
                        gets == 1 && puts == 1 && up == down,
                        "unexpected object traffic"
                    );
                    if trial > 0 {
                        println!(
                            "{kind},{kib},{trial},{name},{inline},{remaining},{up},{puts},{gets},{},{},{},{}",
                            write_cpu.as_micros(),
                            write_wall.as_micros(),
                            read_cpu.as_micros(),
                            read_wall.as_micros()
                        );
                    }
                }
            }
        }
    }
    Ok(())
}
