//! Distributed checkpoint and work queue. PostgreSQL owns the lease clock.

use anyhow::{Result, anyhow, ensure};
use roder_api::inference::AgentInferenceRequest;
use roder_api::transcript::TranscriptItem;
use sqlx_core::{connection::Connection, pool::Pool, query::query, raw_sql::raw_sql, row::Row};
use sqlx_postgres::{PgPoolOptions, PgRow, Postgres};

use crate::store::{Metered, initial_state, meter};
use crate::{Effect, Event, Job, Lease, Status, checkpoint};

#[derive(Clone)]
pub struct PostgresStore {
    pub(crate) pool: Pool<Postgres>,
}

impl PostgresStore {
    pub async fn connect(url: &str) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(5)
            .test_before_acquire(false)
            .before_acquire(|conn, meta| {
                Box::pin(async move {
                    if meta.idle_for.as_secs() >= 30 {
                        conn.ping().await?;
                    }
                    Ok(true)
                })
            })
            .connect(url)
            .await?;
        let mut tx = pool.begin().await?;
        // Serialize schema initialization when multiple workers start together.
        query("SELECT pg_advisory_xact_lock(hashtext('roder_durable_schema')::bigint)")
            .execute(&mut *tx)
            .await?;
        raw_sql(
            "CREATE TABLE IF NOT EXISTS roder_durable_runs(
                id TEXT PRIMARY KEY, tenant TEXT NOT NULL, request TEXT NOT NULL,
                state BYTEA NOT NULL, revision BIGINT NOT NULL DEFAULT 0, token TEXT,
                ready_at TIMESTAMPTZ DEFAULT clock_timestamp());
             DO $migration$
             BEGIN
                IF EXISTS (SELECT 1 FROM pg_attribute
                    WHERE attrelid='roder_durable_runs'::regclass
                      AND attname='state' AND atttypid='text'::regtype) THEN
                    ALTER TABLE roder_durable_runs ALTER COLUMN state TYPE bytea
                        USING convert_to(state,'UTF8');
                END IF;
             END $migration$;
             ALTER TABLE roder_durable_runs ADD COLUMN IF NOT EXISTS reserved_revision BIGINT NOT NULL DEFAULT -1;
             CREATE INDEX IF NOT EXISTS roder_durable_ready
                ON roder_durable_runs(ready_at,id) WHERE ready_at IS NOT NULL;
             CREATE TABLE IF NOT EXISTS roder_durable_transitions(
                run TEXT NOT NULL REFERENCES roder_durable_runs(id),
                revision BIGINT NOT NULL, items TEXT NOT NULL,
                cpu_ns BIGINT NOT NULL CHECK (cpu_ns >= 0), usage TEXT, bill_id TEXT,
                PRIMARY KEY(run,revision));
             ALTER TABLE roder_durable_transitions ADD COLUMN IF NOT EXISTS meter_version SMALLINT NOT NULL DEFAULT 1;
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
            .bind(checkpoint::encode(&state)?)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Enqueue a burst of independent turns for one tenant in one atomic insert.
    pub async fn start_batch_for(
        &self,
        tenant: &str,
        mut turns: Vec<(&str, AgentInferenceRequest)>,
    ) -> Result<()> {
        let n = turns.len();
        ensure!((1..=64).contains(&n), "invalid batch size");
        ensure!(!tenant.trim().is_empty(), "empty tenant");
        if n == 1 {
            let (id, request) = turns.remove(0);
            return self.start_for(tenant, id, request).await;
        }
        let mut ids = Vec::with_capacity(n);
        let mut requests = Vec::with_capacity(n);
        let mut states = Vec::with_capacity(n);
        for (id, request) in turns {
            ensure!(!id.trim().is_empty(), "empty run id");
            ids.push(id);
            states.push(checkpoint::encode(&initial_state(&request)?)?);
            requests.push(serde_json::to_string(&request)?);
        }
        query("INSERT INTO roder_durable_runs(tenant,id,request,state)
               SELECT $1,id,request,state FROM unnest($2::text[],$3::text[],$4::bytea[]) AS b(id,request,state)")
            .bind(tenant).bind(ids).bind(requests).bind(states).execute(&self.pool).await?;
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
            state: checkpoint::decode(row.try_get("state")?)?,
            revision: row.try_get("revision")?,
            cpu_ns: row.try_get("cpu_ns")?,
        })
    }

    pub async fn claim(&self, seconds: u32) -> Result<Option<Job>> {
        Ok(self.claim_batch(seconds, 1).await?.pop())
    }

    /// Claim up to `limit` independent jobs. Only claim available dispatch capacity.
    pub async fn claim_batch(&self, seconds: u32, limit: usize) -> Result<Vec<Job>> {
        ensure!((1..=86400).contains(&seconds), "invalid lease duration");
        ensure!((1..=64).contains(&limit), "invalid batch size");
        let rows = query(
            "WITH next_run AS (
                SELECT id FROM roder_durable_runs WHERE ready_at <= statement_timestamp()
                ORDER BY ready_at,id LIMIT $1 FOR UPDATE SKIP LOCKED
             )
             UPDATE roder_durable_runs r
             SET token=gen_random_uuid()::text, ready_at=clock_timestamp() + $2 * interval '1 second'
             FROM next_run WHERE r.id=next_run.id
             RETURNING r.id,r.revision,r.state,r.token,
               CASE WHEN get_byte(r.state,0)<>$3 THEN r.request END AS request,
               CASE WHEN r.revision>0 AND get_byte(r.state,0)<>$3 THEN
                 (SELECT string_agg(items,chr(10) ORDER BY t.revision)
                  FROM roder_durable_transitions t WHERE t.run=r.id AND t.revision<r.revision)
               END AS history",
        )
        .bind(i64::try_from(limit)?)
        .bind(f64::from(seconds))
        .bind(i32::from(checkpoint::V1_TOOL))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(Self::decode_job).collect()
    }

    fn decode_job(row: PgRow) -> Result<Job> {
        let raw: &[u8] = row.try_get("state")?;
        let mut lease = Lease {
            run: row.try_get("id")?,
            revision: row.try_get("revision")?,
            token: row.try_get("token")?,
            checkpoint: None,
        };
        let mut state = checkpoint::decode(raw)?;
        // Reuse the decoded allowlist without pinning large tool payloads.
        let cache = raw.len() <= 4096 && state.allowed.len() <= 64;
        let call = if cache {
            state.pending.front().cloned()
        } else {
            state.pending.pop_front()
        };
        let effect = if let Some(call) = call {
            Effect::Tool(call)
        } else {
            let mut request: AgentInferenceRequest = serde_json::from_str(row.try_get("request")?)?;
            // meter() writes compact JSON: embedded newlines are escaped.
            if let Some(history) = row.try_get::<Option<&str>, _>("history")? {
                for items in history.lines() {
                    request
                        .transcript
                        .extend(serde_json::from_str::<Vec<TranscriptItem>>(items)?);
                }
            }
            Effect::Infer(Box::new(request))
        };
        if cache {
            lease.checkpoint = Some(Box::new(state));
        }
        Ok(Job { lease, effect })
    }

    /// Reserve this logical operation once, even across lease changes.
    pub async fn reserve(&self, lease: &Lease) -> Result<()> {
        self.reserve_for(lease, None).await
    }

    /// Fence, reserve and refresh a lease atomically before external dispatch.
    pub async fn reserve_and_renew(&self, lease: &Lease, seconds: u32) -> Result<()> {
        ensure!((1..=86400).contains(&seconds), "invalid lease duration");
        self.reserve_for(lease, Some(seconds)).await
    }

    async fn reserve_for(&self, lease: &Lease, seconds: Option<u32>) -> Result<()> {
        let changed = query(
            "UPDATE roder_durable_runs SET reserved_revision=revision,
               ready_at=coalesce(clock_timestamp() + $4 * interval '1 second',ready_at)
             WHERE id=$1 AND revision=$2 AND token=$3 AND ready_at>clock_timestamp()
               AND reserved_revision<revision",
        )
        .bind(&lease.run)
        .bind(lease.revision)
        .bind(&lease.token)
        .bind(seconds.map(f64::from))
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

    async fn prepare(&self, lease: &Lease, event: Event) -> Result<Metered> {
        if let Some(state) = lease.checkpoint.as_deref() {
            meter(state.clone(), event)
        } else {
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
            meter(checkpoint::decode(row.try_get("state")?)?, event)
        }
    }

    /// Commit a bounded group atomically. A stale or duplicate lease rolls back
    /// the entire group. Retry verified results, never re-run external effects.
    pub async fn complete_batch(&self, mut jobs: Vec<(&Lease, Event)>) -> Result<()> {
        let n = jobs.len();
        ensure!((1..=64).contains(&n), "invalid batch size");
        if n == 1 {
            let (lease, event) = jobs.remove(0);
            return self.complete(lease, event).await;
        }
        let mut runs = Vec::with_capacity(n);
        let mut revisions = Vec::with_capacity(n);
        let mut tokens = Vec::with_capacity(n);
        let mut states = Vec::with_capacity(n);
        let mut finished = Vec::with_capacity(n);
        let mut items = Vec::with_capacity(n);
        let mut cpu = Vec::with_capacity(n);
        let mut usage = Vec::with_capacity(n);
        for (lease, event) in jobs {
            let delta = self.prepare(lease, event).await?;
            runs.push(lease.run.as_str());
            revisions.push(lease.revision);
            tokens.push(lease.token.as_str());
            states.push(delta.checkpoint);
            finished.push(delta.finished);
            items.push(delta.items);
            cpu.push(delta.cpu_ns);
            usage.push(delta.usage);
        }
        let mut tx = self.pool.begin().await?;
        let changed = query(
            "WITH advanced AS (
                UPDATE roder_durable_runs r
                SET state=b.state, revision=r.revision+1, token=NULL,
                    ready_at=CASE WHEN b.finished THEN NULL ELSE clock_timestamp() END
                FROM unnest($1::text[], $2::bigint[], $3::text[], $4::bytea[],
                            $5::boolean[], $6::text[], $7::bigint[], $8::text[])
                    AS b(id,revision,token,state,finished,items,cpu_ns,usage)
                WHERE r.id=b.id AND r.revision=b.revision AND r.token=b.token
                    AND r.ready_at>clock_timestamp()
                RETURNING r.id,b.revision,b.items,b.cpu_ns,b.usage
             )
             INSERT INTO roder_durable_transitions(run,revision,items,cpu_ns,usage,meter_version)
             SELECT *,2 FROM advanced",
        )
        .bind(runs)
        .bind(revisions)
        .bind(tokens)
        .bind(states)
        .bind(finished)
        .bind(items)
        .bind(cpu)
        .bind(usage)
        .execute(&mut *tx)
        .await?;
        ensure!(
            changed.rows_affected() == n as u64,
            "stale or duplicate batch lease"
        );
        tx.commit().await?;
        Ok(())
    }

    pub async fn complete(&self, lease: &Lease, event: Event) -> Result<()> {
        let delta = self.prepare(lease, event).await?;
        // Fence again after computation. The checkpoint and ledger commit together.
        let changed = query(
            "WITH advanced AS (
                UPDATE roder_durable_runs
                SET state=$4, revision=revision+1, token=NULL,
                    ready_at=CASE WHEN $5 THEN NULL ELSE clock_timestamp() END
                WHERE id=$1 AND revision=$2 AND token=$3 AND ready_at>clock_timestamp()
                RETURNING id
             )
             INSERT INTO roder_durable_transitions(run,revision,items,cpu_ns,usage,meter_version)
             SELECT id,$2,$6,$7,$8,2 FROM advanced",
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
