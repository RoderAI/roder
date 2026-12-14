use std::time::Duration;

use anyhow::{Result, ensure};
use sqlx_core::{query::query, row::Row};
use sqlx_postgres::{PgListener, PgPoolOptions};
use tokio::{sync::mpsc, task::JoinHandle};

use super::PostgresStore;
use crate::Job;

#[derive(Debug, Default, Clone, Copy)]
pub struct TenantLimits {
    pub concurrency: Option<i32>,
    pub max_open: Option<i32>,
    /// Absolute lifetime ceiling, not reset by invoice settlement.
    pub cpu_budget_ns: Option<i64>,
}

pub struct ReadyQueue {
    store: PostgresStore,
    wakes: mpsc::Receiver<()>,
    listener: JoinHandle<()>,
}

impl Drop for ReadyQueue {
    fn drop(&mut self) {
        self.listener.abort();
    }
}

impl PostgresStore {
    /// Operator-only. Returns cumulative committed CPU even when limits are removed.
    pub async fn set_limits(&self, tenant: &str, limits: TenantLimits) -> Result<i64> {
        ensure!(!tenant.trim().is_empty(), "empty tenant");
        Ok(query(
            "INSERT INTO roder_tenants(tenant,concurrency,max_open,budget)
             VALUES($1,$2,$3,$4) ON CONFLICT(tenant) DO UPDATE SET
             concurrency=$2,max_open=$3,budget=$4 RETURNING spent",
        )
        .bind(tenant)
        .bind(limits.concurrency)
        .bind(limits.max_open)
        .bind(limits.cpu_budget_ns)
        .fetch_one(&self.pool)
        .await?
        .try_get("spent")?)
    }

    /// One dedicated session per dispatcher, never per suspended run.
    pub async fn listen(&self) -> Result<ReadyQueue> {
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect_with((*self.pool.connect_options()).clone())
            .await?;
        let mut listener = PgListener::connect_with(&pool).await?;
        listener.listen("roder_ready").await?;
        // Drain notifications even while dispatch is saturated. A single
        // pending wake suffices: the next claim rechecks durable state.
        let (tx, wakes) = mpsc::channel(1);
        let listener = tokio::spawn(async move {
            while listener.try_recv().await.is_ok() {
                let _ = tx.try_send(());
            }
        });
        Ok(ReadyQueue {
            store: self.clone(),
            wakes,
            listener,
        })
    }

    async fn next_delay(&self) -> Result<Duration> {
        let ms: Option<f64> = query(
            "SELECT extract(epoch FROM min(greatest(due.at,capacity.at))-statement_timestamp())::float8 * 1000 AS ms
             FROM roder_tenants t
             CROSS JOIN LATERAL (
                SELECT ready_at AS at FROM roder_durable_runs
                WHERE tenant=t.tenant AND quarantine IS NULL AND ready_at IS NOT NULL
                  AND reserved_revision<>revision ORDER BY ready_at,id LIMIT 1
             ) due
             LEFT JOIN LATERAL (
                SELECT min(ready_at) AS at FROM roder_durable_runs
                WHERE tenant=t.tenant AND token IS NOT NULL AND ready_at>statement_timestamp()
                  AND t.concurrency IS NOT NULL HAVING count(*)>=t.concurrency
             ) capacity ON true
             WHERE t.budget IS NULL OR t.spent<t.budget"
        ).fetch_one(&self.pool).await?.try_get("ms")?;
        // Back off on locked rows; periodically repair missed notifications.
        Ok(Duration::from_millis(
            ms.unwrap_or(60_000.).ceil().clamp(25., 60_000.) as u64,
        ))
    }
}

impl ReadyQueue {
    pub async fn claim_when_ready(&mut self, seconds: u32, limit: usize) -> Result<Vec<Job>> {
        loop {
            let _ = self.wakes.try_recv();
            let jobs = self.store.claim_batch(seconds, limit).await?;
            if !jobs.is_empty() {
                return Ok(jobs);
            }
            let delay = self.store.next_delay().await?;
            tokio::select! {
                wake = self.wakes.recv() => ensure!(wake.is_some(), "listener stopped; reopen dispatcher"),
                _ = tokio::time::sleep(delay) => {}
            }
        }
    }
}
