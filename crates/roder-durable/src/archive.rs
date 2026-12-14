//! Explicit cold storage for one terminal, inline PostgreSQL run.
use anyhow::{Result, bail, ensure};
use roder_api::inference::AgentInferenceRequest;
use roder_api::transcript::TranscriptItem;
use serde::{Deserialize, Serialize};
use sqlx_core::{query::query, row::Row};

use crate::{State, checkpoint, payload::PayloadStorage, postgres::PostgresStore};

const LIMIT: usize = 64 * 1024 * 1024;
const RAW: &[u8] = b"RDW\x01\x00";
const ZSTD: &[u8] = b"RDW\x01\x01";

#[derive(Clone, Copy, Debug)]
pub enum ArchiveCodec {
    Postcard,
    Zstd1,
    Zstd3,
}

// Keep provider-defined JSON intact: arbitrary serde_json::Value cannot
// round-trip through a non-self-describing positional format directly.
#[derive(Serialize, Deserialize)]
struct WindowV1 {
    tenant: String,
    run: String,
    request: String,
    deltas: Vec<String>,
    checkpoint: Vec<u8>,
}

pub struct ArchivedWindow {
    pub request: AgentInferenceRequest,
    pub state: State,
}

impl WindowV1 {
    fn replay(&self) -> Result<ArchivedWindow> {
        let state = checkpoint::decode(&self.checkpoint)?;
        ensure!(state.outcome.is_some(), "window is still active");
        let mut request: AgentInferenceRequest = serde_json::from_str(&self.request)?;
        for delta in &self.deltas {
            request
                .transcript
                .extend(serde_json::from_str::<Vec<TranscriptItem>>(delta)?);
        }
        Ok(ArchivedWindow { request, state })
    }

    fn encode(&self, codec: ArchiveCodec) -> Result<Vec<u8>> {
        let mut raw = postcard::to_extend(self, RAW.to_vec())?;
        ensure!(raw.len() <= LIMIT, "archive too large");
        let level = match codec {
            ArchiveCodec::Postcard => return Ok(raw),
            ArchiveCodec::Zstd1 => 1,
            ArchiveCodec::Zstd3 => 3,
        };
        let compressed = zstd::bulk::compress(&raw[RAW.len()..], level)?;
        if compressed.len() < raw.len() - RAW.len() {
            raw.clear();
            raw.extend_from_slice(ZSTD);
            raw.extend_from_slice(&compressed);
        }
        Ok(raw)
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= LIMIT, "archive too large");
        let decompressed;
        let payload = if let Some(payload) = bytes.strip_prefix(RAW) {
            payload
        } else if let Some(frame) = bytes.strip_prefix(ZSTD) {
            decompressed = zstd::bulk::decompress(frame, LIMIT - RAW.len())?;
            &decompressed
        } else {
            bail!("unsupported archive format");
        };
        let (window, rest) = postcard::take_from_bytes(payload)?;
        ensure!(rest.is_empty(), "trailing archive data");
        Ok(window)
    }
}

impl PostgresStore {
    /// Publish one complete window. Returns false if already archived.
    /// No database lock or transaction spans the object upload.
    pub async fn archive_closed(
        &self,
        tenant: &str,
        run: &str,
        storage: &PayloadStorage,
        codec: ArchiveCodec,
    ) -> Result<bool> {
        self.publish_archive(tenant, run, storage, codec, None)
            .await
    }

    pub(crate) async fn publish_archive(
        &self,
        tenant: &str,
        run: &str,
        storage: &PayloadStorage,
        codec: ArchiveCodec,
        ticket: Option<&str>,
    ) -> Result<bool> {
        let PayloadStorage::Objects(objects) = storage else {
            bail!("object storage required")
        };
        let row = query(
            "SELECT archive_ref,revision,request,state,
             ARRAY(SELECT items FROM roder_durable_transitions t WHERE t.run=r.id
                   AND t.revision>=0 AND t.revision<r.revision ORDER BY t.revision) AS deltas
             FROM roder_durable_runs r WHERE tenant=$1 AND id=$2
               AND ready_at IS NULL AND quarantine IS NULL AND token IS NULL",
        )
        .bind(tenant)
        .bind(run)
        .fetch_one(&self.pool)
        .await?;
        if row.try_get::<Option<&str>, _>("archive_ref")?.is_some() {
            return Ok(false);
        }
        let revision: i64 = row.try_get("revision")?;
        let window = WindowV1 {
            tenant: tenant.into(),
            run: run.into(),
            request: row.try_get("request")?,
            deltas: row.try_get("deltas")?,
            checkpoint: row.try_get("state")?,
        };
        ensure!(window.deltas.len() as i64 == revision, "incomplete history");
        drop(row);
        let bytes = tokio::task::spawn_blocking(move || {
            // Refuse damaged or already externalized payloads before replacing them.
            window.replay()?;
            window.encode(codec)
        })
        .await??;
        let key = PayloadStorage::put(&self.pool, objects.as_ref(), bytes).await?;
        let mut tx = self.pool.begin().await?;
        let update = query(
            "UPDATE roder_durable_runs SET archive_ref=$4,request='',archive_after=NULL,archive_ticket=NULL
            WHERE tenant=$1 AND id=$2 AND revision=$3 AND archive_ref IS NULL
              AND ($5::text IS NULL OR (archive_ticket=$5 AND archive_after>clock_timestamp()))
              AND ready_at IS NULL AND quarantine IS NULL AND token IS NULL",
        )
        .bind(tenant)
        .bind(run)
        .bind(revision)
        .bind(key)
        .bind(ticket)
        .execute(&mut *tx)
        .await?;
        if update.rows_affected() == 0 {
            tx.rollback().await?;
            return Ok(false);
        }
        let cleared = query("UPDATE roder_durable_transitions SET items='[]' WHERE run=$1")
            .bind(run)
            .execute(&mut *tx)
            .await?;
        ensure!(
            cleared.rows_affected() == revision as u64,
            "history changed"
        );
        tx.commit().await?;
        Ok(true)
    }

    /// Fetch only on explicit history retrieval; never used by claim or status.
    pub async fn fetch_archive(
        &self,
        tenant: &str,
        run: &str,
        storage: &PayloadStorage,
    ) -> Result<ArchivedWindow> {
        let row = query(
            "SELECT archive_ref,revision FROM roder_durable_runs
                         WHERE tenant=$1 AND id=$2 AND archive_ref IS NOT NULL",
        )
        .bind(tenant)
        .bind(run)
        .fetch_one(&self.pool)
        .await?;
        let revision: i64 = row.try_get("revision")?;
        let bytes = storage.get(row.try_get("archive_ref")?).await?;
        let (tenant, run) = (tenant.to_owned(), run.to_owned());
        tokio::task::spawn_blocking(move || {
            let window = WindowV1::decode(&bytes)?;
            ensure!(
                window.tenant == tenant
                    && window.run == run
                    && window.deltas.len() as i64 == revision,
                "wrong archive identity"
            );
            window.replay()
        })
        .await?
    }
}

#[test]
fn archive_wire_format() -> Result<()> {
    let fixture = WindowV1 {
        tenant: "a".into(),
        run: "b".into(),
        request: "{}".into(),
        deltas: vec!["[]".into()],
        checkpoint: vec![16],
    };
    let mut raw = fixture.encode(ArchiveCodec::Postcard)?;
    assert_eq!(raw, b"RDW\x01\x00\x01a\x01b\x02{}\x01\x02[]\x01\x10");
    assert_eq!(fixture.encode(ArchiveCodec::Zstd1)?, raw);
    assert!(WindowV1::decode(&raw[..raw.len() - 1]).is_err());
    raw.push(1);
    assert!(WindowV1::decode(&raw).is_err());
    assert!(WindowV1::decode(b"RDW\x02\x00").is_err());
    let large = WindowV1 {
        request: "abc".repeat(5000),
        ..fixture
    };
    for codec in [ArchiveCodec::Zstd1, ArchiveCodec::Zstd3] {
        let bytes = large.encode(codec)?;
        assert!(bytes.starts_with(ZSTD));
        assert_eq!(WindowV1::decode(&bytes)?.request, large.request);
        assert!(WindowV1::decode(&bytes[..bytes.len() - 1]).is_err());
    }
    Ok(())
}
