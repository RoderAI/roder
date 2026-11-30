use roder_api::memory::{MemoryCitation, MemoryId, MemoryRecord, MemoryScope, MemorySearchResult};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;

use crate::client::HonchoMessage;

/// Equality-only filters; Honcho's filter language matches message columns
/// and nested metadata keys.
pub(super) fn live_filters(peer_id: &str, scope_id: Option<&str>) -> Value {
    let mut metadata = json!({ "roder_memory": true, "roder_deleted": false });
    if let Some(scope_id) = scope_id {
        metadata["roder_scope"] = Value::String(scope_id.to_string());
    }
    json!({ "peer_id": peer_id, "metadata": metadata })
}

pub(super) fn message_metadata(record: &MemoryRecord) -> Value {
    let hash = record
        .content_hash
        .clone()
        .unwrap_or_else(|| content_hash(&record.text));
    json!({
        "roder_memory": true,
        "roder_scope": record.scope.stable_id(),
        "roder_content_hash": hash,
        "roder_metadata": record.metadata,
        "roder_deleted": false,
        "roder_created_at": format_time(record.created_at),
        "roder_updated_at": format_time(OffsetDateTime::now_utc()),
    })
}

pub(super) fn merge_metadata(metadata: &mut Value, patch: Value) {
    let (Some(object), Some(patch)) = (metadata.as_object_mut(), patch.as_object()) else {
        return;
    };
    for (key, value) in patch {
        object.insert(key.clone(), value.clone());
    }
}

pub(super) fn metadata_flag(metadata: &Value, key: &str) -> bool {
    metadata.get(key).and_then(Value::as_bool).unwrap_or(false)
}

pub(super) fn records_from_messages(
    messages: Vec<HonchoMessage>,
    peer_id: &str,
    scope: Option<&MemoryScope>,
) -> Vec<MemoryRecord> {
    messages
        .iter()
        .filter(|message| message.peer_id == peer_id)
        .filter_map(|message| record_from_message(message, &message.session_id))
        .filter(|record| !record.deleted)
        .filter(|record| scope.is_none_or(|scope| record.scope == *scope))
        .collect()
}

pub(super) fn record_from_message(message: &HonchoMessage, session: &str) -> Option<MemoryRecord> {
    let metadata = &message.metadata;
    if !metadata_flag(metadata, "roder_memory") {
        return None;
    }
    let scope = metadata
        .get("roder_scope")
        .and_then(Value::as_str)
        .and_then(parse_stable_id)?;
    let created_at = metadata
        .get("roder_created_at")
        .and_then(Value::as_str)
        .or(message.created_at.as_deref())
        .and_then(|value| parse_time(value).ok())
        .unwrap_or(OffsetDateTime::UNIX_EPOCH);
    let updated_at = metadata
        .get("roder_updated_at")
        .and_then(Value::as_str)
        .and_then(|value| parse_time(value).ok())
        .unwrap_or(created_at);
    Some(MemoryRecord {
        id: Some(compose_id(session, &message.id)),
        scope,
        text: message.content.clone(),
        content_hash: metadata
            .get("roder_content_hash")
            .and_then(Value::as_str)
            .map(str::to_string),
        metadata: metadata
            .get("roder_metadata")
            .cloned()
            .unwrap_or(Value::Null),
        usage: None,
        deleted: metadata_flag(metadata, "roder_deleted"),
        created_at,
        updated_at,
    })
}

pub(super) fn search_result(record: MemoryRecord, score: f32) -> MemorySearchResult {
    let citation = record.id.clone().map(|memory_id| MemoryCitation {
        memory_id,
        scope_id: record.scope.stable_id(),
        snippet: snippet(&record.text),
        score_millis: (score.max(0.0) * 1000.0) as u32,
    });
    MemorySearchResult {
        record,
        score,
        citation,
    }
}

/// Memory ids are `{honcho_session_id}/{honcho_message_id}` so a record can
/// be addressed without a session lookup. Honcho ids never contain `/`.
pub fn compose_id(session: &str, message: &str) -> MemoryId {
    format!("{session}/{message}")
}

pub(super) fn split_id(id: &str) -> Option<(String, String)> {
    let (session, message) = id.split_once('/')?;
    if session.is_empty() || message.is_empty() {
        return None;
    }
    Some((session.to_string(), message.to_string()))
}

fn parse_stable_id(stable_id: &str) -> Option<MemoryScope> {
    if stable_id == "global" {
        return Some(MemoryScope::Global);
    }
    let (kind, value) = stable_id.split_once(':')?;
    let value = value.to_string();
    match kind {
        "user" => Some(MemoryScope::User(value)),
        "workspace" => Some(MemoryScope::Workspace(value)),
        "project" => Some(MemoryScope::Project(value)),
        "thread" => Some(MemoryScope::Thread(value)),
        _ => None,
    }
}

/// Honcho resource ids only allow `[A-Za-z0-9_-]`.
pub(super) fn sanitize_id(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect()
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

fn content_hash(text: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HonchoMemoryConfig, HonchoMemoryStore};

    fn config(session_id: Option<&str>) -> HonchoMemoryConfig {
        HonchoMemoryConfig {
            api_key: "key".to_string(),
            base_url: "http://localhost:1".to_string(),
            workspace_id: "ws".to_string(),
            peer_id: "peer".to_string(),
            session_id: session_id.map(str::to_string),
        }
    }

    #[test]
    fn scope_maps_to_sanitized_session_id() {
        let store = HonchoMemoryStore::new(config(None));
        assert_eq!(
            store.session_id_for_scope(&MemoryScope::Global),
            "roder-memory-global"
        );
        assert_eq!(
            store.session_id_for_scope(&MemoryScope::Workspace("a b/c".to_string())),
            "roder-memory-workspace-a-b-c"
        );
    }

    #[test]
    fn pinned_session_overrides_scope_mapping() {
        let store = HonchoMemoryStore::new(config(Some("pinned")));
        assert_eq!(
            store.session_id_for_scope(&MemoryScope::Thread("t".to_string())),
            "pinned"
        );
    }

    #[test]
    fn memory_ids_round_trip_session_and_message() {
        let id = compose_id("roder-memory-global", "msg-1");
        assert_eq!(
            split_id(&id),
            Some(("roder-memory-global".to_string(), "msg-1".to_string()))
        );
        assert_eq!(split_id("missing-separator"), None);
    }

    #[test]
    fn stable_ids_round_trip_scopes() {
        for scope in [
            MemoryScope::Global,
            MemoryScope::User("u".to_string()),
            MemoryScope::Workspace("w".to_string()),
            MemoryScope::Project("p".to_string()),
            MemoryScope::Thread("t".to_string()),
        ] {
            assert_eq!(parse_stable_id(&scope.stable_id()), Some(scope));
        }
        assert_eq!(parse_stable_id("nonsense"), None);
    }

    #[test]
    fn record_round_trips_through_message_metadata() {
        let record = MemoryRecord {
            id: None,
            scope: MemoryScope::Project("p".to_string()),
            text: "remember this".to_string(),
            content_hash: None,
            metadata: serde_json::json!({ "source": "test" }),
            usage: None,
            deleted: false,
            created_at: OffsetDateTime::now_utc(),
            updated_at: OffsetDateTime::now_utc(),
        };
        let message = HonchoMessage {
            id: "msg-1".to_string(),
            content: record.text.clone(),
            peer_id: "peer".to_string(),
            session_id: "session".to_string(),
            metadata: message_metadata(&record),
            created_at: None,
        };
        let parsed = record_from_message(&message, "session").unwrap();
        assert_eq!(parsed.scope, record.scope);
        assert_eq!(parsed.text, record.text);
        assert_eq!(parsed.metadata, record.metadata);
        assert_eq!(parsed.id.as_deref(), Some("session/msg-1"));
        assert!(!parsed.deleted);
        assert_eq!(parsed.content_hash, Some(content_hash(&record.text)));
    }
}
