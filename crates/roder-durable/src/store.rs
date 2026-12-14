use std::path::Path;

use anyhow::{Result, ensure};
use roder_api::inference::AgentInferenceRequest;
use roder_api::tools::ToolChoice;
use roder_api::transcript::TranscriptItem;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;
use uuid::Uuid;

use crate::{Effect, Event, Job, Lease, State, checkpoint, cpu_ns};

pub struct Store(pub(crate) Connection);

pub(crate) struct Metered {
    pub checkpoint: Vec<u8>,
    pub items: String,
    pub usage: Option<String>,
    pub cpu_ns: i64,
    pub finished: bool,
}

pub(crate) fn meter(mut state: State, event: Event) -> Result<Metered> {
    // Two OS thread-clock reads. No checkpoint work, awaits or thread changes
    // inside the billable interval. Failed transitions never reach the ledger.
    let before = cpu_ns()?;
    let mut delta = state.advance(event)?;
    let elapsed = cpu_ns()?
        .checked_sub(before)
        .ok_or_else(|| anyhow::anyhow!("CPU clock regressed"))?;
    crate::profile::record_transition(elapsed);
    delta.materialize(&state);
    let checkpoint = checkpoint::encode(&state)?;
    let items = serde_json::to_string(&delta.items)?;
    let usage = delta.usage.map(|u| serde_json::to_string(&u)).transpose()?;
    Ok(Metered {
        checkpoint,
        items,
        usage,
        cpu_ns: i64::try_from(elapsed)?,
        finished: state.outcome.is_some(),
    })
}

pub(crate) fn initial_state(request: &AgentInferenceRequest) -> Result<State> {
    ensure!(
        request.instructions.developer_context.is_none(),
        "volatile developer context cannot be persisted"
    );
    let allowed = request
        .tools
        .iter()
        .filter(|tool| match &request.tool_choice {
            ToolChoice::None => false,
            ToolChoice::Specific(name) => name == &tool.name,
            _ => true,
        })
        .map(|tool| tool.name.clone())
        .collect::<std::collections::HashSet<_>>();
    Ok(State {
        round: 0,
        pending: Default::default(),
        outcome: None,
        allowed: allowed.into(),
    })
}

#[derive(Serialize)]
pub struct Status {
    pub state: State,
    pub revision: i64,
    pub cpu_ns: i64,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let mut db = Connection::open(path)?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(
            matches!(version, 0..=5),
            "unsupported checkpoint schema {version}"
        );
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=FULL;
             PRAGMA foreign_keys=ON;",
        )?;
        if version == 5 {
            return Ok(Self(db));
        }
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < 2 {
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS runs(
               id TEXT PRIMARY KEY, request TEXT NOT NULL, state BLOB NOT NULL,
               revision INTEGER NOT NULL DEFAULT 0, token TEXT,
               ready_at REAL DEFAULT 0);
             CREATE INDEX IF NOT EXISTS ready ON runs(ready_at) WHERE ready_at IS NOT NULL;
             CREATE TABLE IF NOT EXISTS transitions(
               run TEXT NOT NULL REFERENCES runs(id), revision INTEGER NOT NULL,
               items TEXT NOT NULL, cpu_ns INTEGER NOT NULL, usage TEXT,
               PRIMARY KEY(run, revision));
             ALTER TABLE runs ADD COLUMN tenant TEXT NOT NULL DEFAULT 'default';
             ALTER TABLE transitions ADD COLUMN bill_id TEXT;
             CREATE INDEX runs_tenant ON runs(tenant);
             CREATE INDEX unbilled ON transitions(run) WHERE bill_id IS NULL;
             PRAGMA user_version=2;",
            )?;
            tx.execute_batch(crate::billing::SCHEMA)?;
        }
        if version < 3 {
            tx.execute_batch(
                "ALTER TABLE runs ADD COLUMN reserved_revision INTEGER NOT NULL DEFAULT -1;
                              PRAGMA user_version=3;",
            )?;
        }
        if version < 4 {
            tx.execute_batch(
                "ALTER TABLE transitions ADD COLUMN meter_version INTEGER NOT NULL DEFAULT 1;
                              PRAGMA user_version=4;",
            )?;
        }
        // SQLite accepts BLOB values in the existing non-strict TEXT column.
        // Fence older workers without rewriting stored checkpoints.
        if version < 5 {
            tx.pragma_update(None, "user_version", 5)?;
        }
        tx.commit()?;
        Ok(Self(db))
    }

    pub fn start(&self, id: &str, request: AgentInferenceRequest) -> Result<()> {
        self.start_for("default", id, request)
    }

    pub fn start_for(&self, tenant: &str, id: &str, request: AgentInferenceRequest) -> Result<()> {
        ensure!(!tenant.trim().is_empty(), "empty tenant");
        ensure!(!id.trim().is_empty(), "empty run id");
        let state = initial_state(&request)?;
        self.0.execute(
            "INSERT INTO runs(tenant,id,request,state,ready_at) VALUES(?,?,?,?,unixepoch('subsec'))",
            params![
                tenant,
                id,
                serde_json::to_string(&request)?,
                checkpoint::encode(&state)?
            ],
        )?;
        Ok(())
    }

    pub fn status(&self, id: &str) -> Result<Status> {
        let (state, revision, cpu_ns) = self.0.query_row(
            "SELECT CAST(state AS BLOB),revision,(SELECT coalesce(sum(cpu_ns),0) FROM transitions WHERE run=runs.id)
             FROM runs WHERE id=?", [id],
            |row| Ok((row.get::<_,Vec<u8>>(0)?, row.get(1)?, row.get(2)?)),
        )?;
        Ok(Status {
            state: checkpoint::decode(&state)?,
            revision,
            cpu_ns,
        })
    }

    pub fn claim(&mut self, seconds: u32) -> Result<Option<Job>> {
        ensure!((1..=86400).contains(&seconds), "invalid lease duration");
        let token = Uuid::new_v4().to_string();
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row = tx.query_row(
            "UPDATE runs SET token=?,ready_at=unixepoch('subsec')+?
             WHERE id=(SELECT id FROM runs WHERE ready_at<=unixepoch('subsec') ORDER BY ready_at,rowid LIMIT 1)
             RETURNING id,revision,CAST(state AS BLOB),tenant",
            params![token, seconds], |r| Ok((r.get::<_,String>(0)?, r.get(1)?, r.get::<_,Vec<u8>>(2)?,r.get(3)?)),
        ).optional()?;
        let Some((run, revision, raw, tenant)) = row else {
            return Ok(None);
        };
        tx.commit()?;
        let lease = Lease {
            run,
            revision,
            token,
            checkpoint: None,
        };
        let mut state = checkpoint::decode(&raw)?;
        let effect = if let Some(call) = state.pending.pop_front() {
            Effect::Tool(call)
        } else {
            let raw: String =
                self.0
                    .query_row("SELECT request FROM runs WHERE id=?", [&lease.run], |r| {
                        r.get(0)
                    })?;
            let mut request: AgentInferenceRequest = serde_json::from_str(&raw)?;
            let mut stmt = self.0.prepare(
                "SELECT items FROM transitions WHERE run=? AND revision<? ORDER BY revision",
            )?;
            for row in stmt.query_map(params![lease.run, revision], |r| r.get::<_, String>(0))? {
                request
                    .transcript
                    .extend(serde_json::from_str::<Vec<TranscriptItem>>(&row?)?);
            }
            Effect::Infer(Box::new(request))
        };
        Ok(Some(Job {
            tenant,
            lease,
            effect,
        }))
    }

    /// Reserve this logical operation once, even across lease changes.
    pub fn reserve(&self, lease: &Lease) -> Result<()> {
        let changed = self.0.execute(
            "UPDATE runs SET reserved_revision=revision
             WHERE id=? AND revision=? AND token=? AND ready_at>unixepoch('subsec')
               AND reserved_revision<revision",
            params![lease.run, lease.revision, lease.token],
        )?;
        ensure!(
            changed == 1,
            "stale lease or already reserved; reconcile before retry"
        );
        Ok(())
    }

    pub fn renew(&self, lease: &Lease, seconds: u32) -> Result<()> {
        ensure!((1..=86400).contains(&seconds), "invalid lease duration");
        let changed = self.0.execute(
            "UPDATE runs SET ready_at=unixepoch('subsec')+?
             WHERE id=? AND revision=? AND token=? AND ready_at>unixepoch('subsec')",
            params![seconds, lease.run, lease.revision, lease.token],
        )?;
        ensure!(changed == 1, "stale lease");
        Ok(())
    }

    pub fn complete(&mut self, lease: &Lease, event: Event) -> Result<()> {
        let raw: Vec<u8> = self.0.query_row(
            "SELECT CAST(state AS BLOB) FROM runs WHERE id=? AND revision=? AND token=? AND ready_at>unixepoch('subsec')",
            params![lease.run, lease.revision, lease.token], |r| r.get(0),
        ).optional()?.ok_or_else(|| anyhow::anyhow!("stale lease"))?;
        let Metered {
            checkpoint,
            items,
            usage,
            cpu_ns,
            finished,
        } = meter(checkpoint::decode(&raw)?, event)?;

        // The row is both checkpoint and outbox. NULL ready_at closes the run.
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "UPDATE runs SET state=?, revision=revision+1, token=NULL,
             ready_at=CASE WHEN ? THEN NULL ELSE unixepoch('subsec') END
             WHERE id=? AND revision=? AND token=? AND ready_at>unixepoch('subsec')",
            params![checkpoint, finished, lease.run, lease.revision, lease.token],
        )?;
        ensure!(changed == 1, "stale lease");
        tx.execute(
            "INSERT INTO transitions(run,revision,items,cpu_ns,usage,meter_version) VALUES(?,?,?,?,?,2)",
            params![lease.run, lease.revision, items, cpu_ns, usage],
        )?;
        tx.commit()?;
        Ok(())
    }
}
