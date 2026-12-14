use std::time::Duration;

use anyhow::Result;
use sqlx_core::{error::Error, query::query, row::Row};

use super::PostgresStore;

fn transient(error: &anyhow::Error) -> bool {
    match error.downcast_ref::<Error>() {
        Some(Error::Io(_) | Error::PoolTimedOut) => true,
        Some(Error::Database(db)) => db.code().is_some_and(|code| {
            code.starts_with("08") || matches!(code.as_ref(), "40001" | "40P01" | "55P03" | "57P01")
        }),
        _ => false,
    }
}

pub(super) async fn read<T, F: Future<Output = Result<T>>>(mut op: impl FnMut() -> F) -> Result<T> {
    for delay in [25, 100, 400] {
        match op().await {
            Err(e) if transient(&e) => tokio::time::sleep(Duration::from_millis(delay)).await,
            result => return result,
        }
    }
    op().await
}

impl PostgresStore {
    // Reuse the metered bytes for retries. A lost COMMIT reply followed by a
    // stale fence is success only for this exact submission, not this run ID.
    pub(super) async fn commit_retry<F: Future<Output = Result<()>>>(
        &self,
        commit: &str,
        count: usize,
        write: impl Fn() -> F,
    ) -> Result<()> {
        let mut attempts = 0;
        let result = read(|| {
            attempts += 1;
            write()
        })
        .await;
        if attempts > 1 && result.is_err() {
            let row =
                query("SELECT count(*) AS n FROM roder_durable_transitions WHERE commit_id=$1")
                    .bind(commit)
                    .fetch_one(&self.pool)
                    .await?;
            if row.try_get::<i64, _>("n")? == count as i64 {
                return Ok(());
            }
        }
        result
    }
}
