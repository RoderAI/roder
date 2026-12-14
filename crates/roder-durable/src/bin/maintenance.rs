//! Opt-in maintenance process. Run migrations separately before starting.
use std::time::Duration;

use anyhow::{Result, ensure};
use roder_durable::maintenance::{Maintenance, RetentionPolicy};
use roder_durable::payload::{AmazonS3Builder, PayloadStorage};
use roder_durable::postgres::PostgresStore;

fn setting(name: &str, default: u64) -> Result<u64> {
    match std::env::var(name) {
        Ok(value) => Ok(value.parse()?),
        Err(std::env::VarError::NotPresent) => Ok(default),
        Err(e) => Err(e.into()),
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    ensure!(
        args.iter()
            .all(|arg| matches!(arg.as_str(), "--once" | "--delete-orphans")),
        "usage: maintenance [--once] [--delete-orphans]"
    );
    let defaults = RetentionPolicy::default();
    let seconds = |key, d: Duration| setting(key, d.as_secs()).map(Duration::from_secs);
    let policy = RetentionPolicy {
        min_bytes: setting("ARCHIVE_MIN_BYTES", defaults.min_bytes)?,
        large_bytes: setting("ARCHIVE_LARGE_BYTES", defaults.large_bytes)?,
        large_after: seconds("ARCHIVE_LARGE_SECONDS", defaults.large_after)?,
        archive_after: seconds("ARCHIVE_AFTER_SECONDS", defaults.archive_after)?,
        orphan_grace: seconds("ARCHIVE_GC_GRACE_SECONDS", defaults.orphan_grace)?,
        interval: seconds("ARCHIVE_INTERVAL_SECONDS", defaults.interval)?,
        batch_size: setting("ARCHIVE_BATCH_SIZE", defaults.batch_size as u64)?.try_into()?,
        delete_orphans: args.iter().any(|arg| arg == "--delete-orphans"),
        ..defaults
    };
    let pg = PostgresStore::connect(&std::env::var("RODER_DURABLE_POSTGRES_URL")?).await?;
    let storage = PayloadStorage::s3(
        AmazonS3Builder::from_env().with_bucket_name(std::env::var("RODER_DURABLE_BUCKET")?),
    )?;
    let maintenance = Maintenance::new(pg, storage, policy)?;
    if args.iter().any(|arg| arg == "--once") {
        let report = maintenance.tick().await?;
        println!("{report:?}");
        ensure!(report.errors.is_empty(), "maintenance errors");
    } else {
        tokio::select! {
            _ = maintenance.run(|result| eprintln!("{result:?}")) => (),
            stopped = tokio::signal::ctrl_c() => stopped?,
        }
    }
    Ok(())
}
