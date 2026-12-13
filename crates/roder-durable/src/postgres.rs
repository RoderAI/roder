//! Distributed checkpoint and work queue. PostgreSQL owns the lease clock.

use anyhow::{Result, anyhow, ensure};
use futures::TryStreamExt;
use roder_api::inference::AgentInferenceRequest;
use roder_api::transcript::TranscriptItem;
use sqlx_core::{pool::Pool, query::query, raw_sql::raw_sql, row::Row};
use sqlx_postgres::{PgPoolOptions, Postgres};
use uuid::Uuid;

use crate::store::{initial_state, meter};
use crate::{Effect, Event, Job, Lease, State, Status};

#[derive(Clone)]
pub struct PostgresStore {
    pub(crate) pool: Pool<Postgres>,
}

impl PostgresStore {
    pub async fn connect(url: &str) -> Result<Self> {
        let pool = PgPoolOptions::new().max_connections(5).connect(url).await?;
        let mut tx = pool.begin().await?;
        // Serialize schema initialization when multiple workers start together.
        query("SELECT pg_advisory_xact_lock(hashtext('roder_durable_schema')::bigint)")
            .execute(&mut *tx)
            .await?;
        raw_sql(
            "CREATE TABLE IF NOT EXISTS roder_durable_runs(
                id TEXT PRIMARY KEY, tenant TEXT NOT NULL, request TEXT NOT NULL,
                state TEXT NOT NULL, revision BIGINT NOT NULL DEFAULT 0, token TEXT,
                ready_at TIMESTAMPTZ DEFAULT clock_timestamp());
             ALTER TABLE roder_durable_runs ADD COLUMN IF NOT EXISTS reserved_revision BIGINT NOT NULL DEFAULT -1;
             CREATE INDEX IF NOT EXISTS roder_durable_ready
                ON roder_durable_runs(ready_at,id) WHERE ready_at IS NOT NULL;
             CREATE TABLE IF NOT EXISTS roder_durable_transitions(
                run TEXT NOT NULL REFERENCES roder_durable_runs(id),
                revision BIGINT NOT NULL, items TEXT NOT NULL,
                cpu_ns BIGINT NOT NULL CHECK (cpu_ns >= 0), usage TEXT, bill_id TEXT,
                PRIMARY KEY(run,revision));
             CREATE INDEX IF NOT EXISTS roder_durable_tenant ON roder_durable_runs(tenant);
             CREATE INDEX IF NOT EXISTS roder_durable_unbilled ON roder_durable_transitions(run)
                WHERE bill_id IS NULL;",
        )
        .execute(&mut *tx)
        .await?;
        raw_sql(crate::billing::SCHEMA).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(Self { pool })
    }

    pub async fn start(&self, id: &str, request: AgentInferenceRequest) -> Result<()> {
        self.start_for("default", id, request).await
    }

    /// IDs are globally unique. Only trusted workers should access this queue.
    pub async fn start_for(
        &self,
        tenant: &str,
        id: &str,
        request: AgentInferenceRequest,
    ) -> Result<()> {
        ensure!(!tenant.trim().is_empty(), "empty tenant");
        ensure!(!id.trim().is_empty(), "empty run id");
        let state = initial_state(&request)?;
        query("INSERT INTO roder_durable_runs(id,tenant,request,state) VALUES($1,$2,$3,$4)")
            .bind(id)
            .bind(tenant)
            .bind(serde_json::to_string(&request)?)
            .bind(serde_json::to_string(&state)?)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn status(&self, id: &str) -> Result<Status> {
        let row = query(
            "SELECT state, revision,
                (SELECT COALESCE(SUM(cpu_ns),0)::bigint FROM roder_durable_transitions
                 WHERE run=r.id) AS cpu_ns
             FROM roder_durable_runs r WHERE id=$1",
        )
        .bind(id)
        .fetch_one(&self.pool)
        .await?;
        Ok(Status {
            state: serde_json::from_str(row.try_get("state")?)?,
            revision: row.try_get("revision")?,
            cpu_ns: row.try_get("cpu_ns")?,
        })
    }

    pub async fn claim(&self, seconds: u32) -> Result<Option<Job>> {
        ensure!((1..=86400).contains(&seconds), "invalid lease duration");
        let token = Uuid::new_v4().to_string();
        let row = query(
            "WITH next_run AS (
                SELECT id FROM roder_durable_runs WHERE ready_at <= statement_timestamp()
                ORDER BY ready_at,id LIMIT 1 FOR UPDATE SKIP LOCKED
             )
             UPDATE roder_durable_runs r
             SET token=$1, ready_at=clock_timestamp() + $2 * interval '1 second'
             FROM next_run WHERE r.id=next_run.id RETURNING r.id,r.revision,r.state",
        )
        .bind(&token)
        .bind(f64::from(seconds))
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let lease = Lease {
            run: row.try_get("id")?,
            revision: row.try_get("revision")?,
            token,
        };
        let mut state: State = serde_json::from_str(row.try_get("state")?)?;
        let effect = if let Some(call) = state.pending.pop_front() {
            Effect::Tool(call)
        } else {
            // Immutable request and transcript prefix: no locks during replay.
            let row = query("SELECT request FROM roder_durable_runs WHERE id=$1")
                .bind(&lease.run)
                .fetch_one(&self.pool)
                .await?;
            let mut request: AgentInferenceRequest = serde_json::from_str(row.try_get("request")?)?;
            let mut rows = query(
                "SELECT items FROM roder_durable_transitions
                 WHERE run=$1 AND revision<$2 ORDER BY revision",
            )
            .bind(&lease.run)
            .bind(lease.revision)
            .fetch(&self.pool);
            while let Some(row) = rows.try_next().await? {
                request
                    .transcript
                    .extend(serde_json::from_str::<Vec<TranscriptItem>>(
                        row.try_get("items")?,
                    )?);
            }
            Effect::Infer(Box::new(request))
        };
        Ok(Some(Job { lease, effect }))
    }

    /// Reserve this logical operation once, even across lease changes.
    pub async fn reserve(&self, lease: &Lease) -> Result<()> {
        let changed = query(
            "UPDATE roder_durable_runs SET reserved_revision=revision
             WHERE id=$1 AND revision=$2 AND token=$3 AND ready_at>clock_timestamp()
               AND reserved_revision<revision",
        )
        .bind(&lease.run)
        .bind(lease.revision)
        .bind(&lease.token)
        .execute(&self.pool)
        .await?;
        ensure!(
            changed.rows_affected() == 1,
            "stale lease or already reserved; reconcile before retry"
        );
        Ok(())
    }

    pub async fn renew(&self, lease: &Lease, seconds: u32) -> Result<()> {
        ensure!((1..=86400).contains(&seconds), "invalid lease duration");
        let changed = query(
            "UPDATE roder_durable_runs
             SET ready_at=clock_timestamp() + $4 * interval '1 second'
             WHERE id=$1 AND revision=$2 AND token=$3 AND ready_at>clock_timestamp()",
        )
        .bind(&lease.run)
        .bind(lease.revision)
        .bind(&lease.token)
        .bind(f64::from(seconds))
        .execute(&self.pool)
        .await?;
        ensure!(changed.rows_affected() == 1, "stale lease");
        Ok(())
    }

    pub async fn complete(&self, lease: &Lease, event: Event) -> Result<()> {
        let row = query(
            "SELECT state FROM roder_durable_runs
             WHERE id=$1 AND revision=$2 AND token=$3 AND ready_at>clock_timestamp()",
        )
        .bind(&lease.run)
        .bind(lease.revision)
        .bind(&lease.token)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| anyhow!("stale lease"))?;
        let delta = meter(row.try_get("state")?, event)?;
        // Fence again after computation. The checkpoint and ledger commit together.
        let changed = query(
            "WITH advanced AS (
                UPDATE roder_durable_runs
                SET state=$4, revision=revision+1, token=NULL,
                    ready_at=CASE WHEN $5 THEN NULL ELSE clock_timestamp() END
                WHERE id=$1 AND revision=$2 AND token=$3 AND ready_at>clock_timestamp()
                RETURNING id
             )
             INSERT INTO roder_durable_transitions(run,revision,items,cpu_ns,usage)
             SELECT id,$2,$6,$7,$8 FROM advanced",
        )
        .bind(&lease.run)
        .bind(lease.revision)
        .bind(&lease.token)
        .bind(delta.checkpoint)
        .bind(delta.finished)
        .bind(delta.items)
        .bind(delta.cpu_ns)
        .bind(delta.usage)
        .execute(&self.pool)
        .await?;
        ensure!(changed.rows_affected() == 1, "stale lease");
        Ok(())
    }
}
