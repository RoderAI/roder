use roder_api::memory::{
    MemoryCitation, MemoryQuery, MemoryRecord, MemoryScope, MemorySearchResult, MemoryUsageMetadata,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;

use crate::embed::MemoryEmbedding;
use crate::scopes;
use crate::vector;

pub(super) fn ensure_scope(conn: &Connection, scope: &MemoryScope) -> anyhow::Result<String> {
    let desc = scopes::descriptor(scope.clone());
    let (kind, value) = match scope {
        MemoryScope::Global => ("global", None),
        MemoryScope::User(value) => ("user", Some(value.as_str())),
        MemoryScope::Workspace(value) => ("workspace", Some(value.as_str())),
        MemoryScope::Project(value) => ("project", Some(value.as_str())),
        MemoryScope::Thread(value) => ("thread", Some(value.as_str())),
    };
    conn.execute(
        "INSERT OR IGNORE INTO memory_scopes(id, kind, value, label, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            desc.id,
            kind,
            value,
            desc.label,
            format_time(OffsetDateTime::now_utc())
        ],
    )?;
    Ok(scope.stable_id())
}

pub(super) fn list_records(
    conn: &Connection,
    scope: Option<MemoryScope>,
    limit: usize,
) -> anyhow::Result<Vec<MemoryRecord>> {
    let limit = limit.clamp(1, 200) as i64;
    let mut records = Vec::new();
    if let Some(scope) = scope {
        let scope_id = scope.stable_id();
        let mut stmt = conn.prepare(
            "SELECT m.id, s.kind, s.value, m.text, m.content_hash, m.metadata, m.created_at, m.updated_at,
                    m.deleted_at IS NOT NULL, COALESCE(u.use_count, 0), u.last_used_at
             FROM memories m
             JOIN memory_scopes s ON s.id = m.scope_id
             LEFT JOIN memory_usage u ON u.memory_id = m.id AND u.scope_id = m.scope_id
             WHERE m.scope_id = ?1 AND m.deleted_at IS NULL
             ORDER BY m.updated_at DESC
             LIMIT ?2",
        )?;
        for row in stmt.query_map(params![scope_id, limit], row_to_record)? {
            records.push(row?);
        }
    } else {
        let mut stmt = conn.prepare(
            "SELECT m.id, s.kind, s.value, m.text, m.content_hash, m.metadata, m.created_at, m.updated_at,
                    m.deleted_at IS NOT NULL, COALESCE(u.use_count, 0), u.last_used_at
             FROM memories m
             JOIN memory_scopes s ON s.id = m.scope_id
             LEFT JOIN memory_usage u ON u.memory_id = m.id AND u.scope_id = m.scope_id
             WHERE m.deleted_at IS NULL
             ORDER BY m.updated_at DESC
             LIMIT ?1",
        )?;
        for row in stmt.query_map(params![limit], row_to_record)? {
            records.push(row?);
        }
    }
    Ok(records)
}

pub(super) fn load_record(conn: &Connection, id: &str) -> anyhow::Result<Option<MemoryRecord>> {
    conn.query_row(
        "SELECT m.id, s.kind, s.value, m.text, m.content_hash, m.metadata, m.created_at, m.updated_at,
                m.deleted_at IS NOT NULL, COALESCE(u.use_count, 0), u.last_used_at
         FROM memories m
         JOIN memory_scopes s ON s.id = m.scope_id
         LEFT JOIN memory_usage u ON u.memory_id = m.id AND u.scope_id = m.scope_id
         WHERE m.id = ?1",
        params![id],
        row_to_record,
    )
    .optional()
    .map_err(Into::into)
}

pub(super) fn search_records(
    conn: &Connection,
    query: MemoryQuery,
    query_embedding: Option<&MemoryEmbedding>,
) -> anyhow::Result<Vec<MemorySearchResult>> {
    let mut records = list_records(conn, None, 1000)?;
    if let Some(scope) = &query.scope {
        let scope_id = scope.stable_id();
        records.retain(|record| {
            record.scope.stable_id() == scope_id
                || (query.include_global && record.scope == MemoryScope::Global)
        });
    }
    let mut results = records
        .into_iter()
        .filter_map(|record| {
            let score = if query.text.trim().is_empty() {
                1.0
            } else if let Some(query_embedding) = query_embedding {
                load_embedding(
                    conn,
                    record.id.as_deref()?,
                    &query_embedding.provider_id,
                    &query_embedding.model,
                )
                .map(|embedding| vector::cosine(&query_embedding.values, &embedding))
                .unwrap_or_else(|_| lexical_score(&query.text, &record.text))
            } else {
                lexical_score(&query.text, &record.text)
            };
            (score > 0.0 || query.text.trim().is_empty()).then(|| {
                let memory_id = record.id.clone().unwrap_or_default();
                MemorySearchResult {
                    citation: Some(MemoryCitation {
                        memory_id,
                        scope_id: record.scope.stable_id(),
                        snippet: snippet(&record.text),
                        score_millis: (score.max(0.0) * 1000.0) as u32,
                    }),
                    record,
                    score,
                }
            })
        })
        .collect::<Vec<_>>();
    results.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    results.truncate(query.limit.max(1));
    for result in &results {
        if let Some(id) = &result.record.id {
            mark_used(conn, id, &result.record.scope)?;
        }
    }
    Ok(results)
}

fn load_embedding(
    conn: &Connection,
    id: &str,
    provider_id: &str,
    model: &str,
) -> anyhow::Result<Vec<f32>> {
    let bytes: Vec<u8> = conn.query_row(
        "SELECT embedding FROM memory_embeddings WHERE memory_id = ?1 AND provider_id = ?2 AND model = ?3",
        params![id, provider_id, model],
        |row| row.get(0),
    )?;
    Ok(vector::decode(&bytes))
}

fn mark_used(conn: &Connection, id: &str, scope: &MemoryScope) -> anyhow::Result<()> {
    let scope_id = scope.stable_id();
    conn.execute(
        "INSERT INTO memory_usage(memory_id, scope_id, use_count, last_used_at)
         VALUES (?1, ?2, 1, ?3)
         ON CONFLICT(memory_id, scope_id) DO UPDATE SET use_count = use_count + 1, last_used_at = excluded.last_used_at",
        params![id, scope_id, format_time(OffsetDateTime::now_utc())],
    )?;
    Ok(())
}

fn row_to_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<MemoryRecord> {
    let id: String = row.get(0)?;
    let kind: String = row.get(1)?;
    let value: Option<String> = row.get(2)?;
    let text: String = row.get(3)?;
    let content_hash: String = row.get(4)?;
    let metadata: String = row.get(5)?;
    let created_at: String = row.get(6)?;
    let updated_at: String = row.get(7)?;
    let deleted: bool = row.get(8)?;
    let use_count: i64 = row.get(9)?;
    let last_used_at: Option<String> = row.get(10)?;
    Ok(MemoryRecord {
        id: Some(id),
        scope: parse_scope(&kind, value),
        text,
        content_hash: Some(content_hash),
        metadata: serde_json::from_str(&metadata).unwrap_or(Value::Null),
        usage: Some(MemoryUsageMetadata {
            use_count: use_count.max(0) as u64,
            last_used_at: last_used_at.and_then(|ts| parse_time(&ts).ok()),
        }),
        deleted,
        created_at: parse_time(&created_at).unwrap_or(OffsetDateTime::UNIX_EPOCH),
        updated_at: parse_time(&updated_at).unwrap_or(OffsetDateTime::UNIX_EPOCH),
    })
}

fn parse_scope(kind: &str, value: Option<String>) -> MemoryScope {
    match kind {
        "global" => MemoryScope::Global,
        "user" => MemoryScope::User(value.unwrap_or_default()),
        "workspace" => MemoryScope::Workspace(value.unwrap_or_default()),
        "project" => MemoryScope::Project(value.unwrap_or_default()),
        "thread" => MemoryScope::Thread(value.unwrap_or_default()),
        _ => MemoryScope::Workspace(value.unwrap_or_else(|| "unknown".to_string())),
    }
}

fn lexical_score(query: &str, text: &str) -> f32 {
    let query = query.to_lowercase();
    let text = text.to_lowercase();
    let terms = query.split_whitespace().collect::<Vec<_>>();
    if terms.is_empty() {
        return 1.0;
    }
    terms.iter().filter(|term| text.contains(**term)).count() as f32 / terms.len() as f32
}

fn snippet(text: &str) -> String {
    const MAX: usize = 180;
    if text.chars().count() <= MAX {
        text.to_string()
    } else {
        let mut out = text.chars().take(MAX).collect::<String>();
        out.push_str("...");
        out
    }
}

pub fn content_hash(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

pub(super) fn format_time(time: OffsetDateTime) -> String {
    time.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| OffsetDateTime::UNIX_EPOCH.to_string())
}

fn parse_time(input: &str) -> anyhow::Result<OffsetDateTime> {
    Ok(OffsetDateTime::parse(
        input,
        &time::format_description::well_known::Rfc3339,
    )?)
}
