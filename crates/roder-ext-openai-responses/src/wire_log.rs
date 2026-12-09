//! Opt-in JSONL dump of Responses wire traffic, for prompt-cache diagnostics.
//!
//! Set `RODER_RESPONSES_WIRE_LOG=/path/to/file.jsonl` to append one line per
//! request sent and per non-delta event received. Request lines hold the JSON
//! body exactly as sent (conversation content included); transport headers,
//! and so credentials, are never written. Received metadata events keep
//! header names only, not values (the routing token stays out of the file),
//! and rate-limit events keep only their type.

use std::io::Write;

use serde_json::{Value, json};

use crate::turn_state::TURN_STATE_KEY;

const WIRE_LOG_ENV: &str = "RODER_RESPONSES_WIRE_LOG";

fn wire_log_path() -> Option<std::path::PathBuf> {
    std::env::var_os(WIRE_LOG_ENV)
        .filter(|path| !path.is_empty())
        .map(Into::into)
}

fn append(line: Value) {
    let Some(path) = wire_log_path() else {
        return;
    };
    if let Ok(mut file) = open_private(&path) {
        let _ = writeln!(file, "{line}");
    }
}

/// Open the log for appending. The file holds whole conversations, so a new
/// one is readable by its owner only.
fn open_private(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

pub(crate) fn log_sent(transport: &str, thread_id: Option<&str>, body: &Value) {
    if wire_log_path().is_none() {
        return;
    }
    let mut body = body.clone();
    if let Some(state) = body.pointer_mut(&format!("/client_metadata/{TURN_STATE_KEY}")) {
        *state = json!("<redacted>");
    }
    append(json!({"dir": "send", "transport": transport, "thread_id": thread_id, "body": body}));
}

pub(crate) fn log_received(transport: &str, thread_id: Option<&str>, event: &Value) {
    if wire_log_path().is_none() {
        return;
    }
    let kind = event
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if kind.ends_with(".delta") {
        return;
    }
    let event = match kind {
        "response.created" | "response.in_progress" => {
            json!({"type": kind, "id": event.pointer("/response/id")})
        }
        "response.metadata" | "codex.response.metadata" => json!({
            "type": kind,
            "keys": event.as_object().map(|fields| fields.keys().cloned().collect::<Vec<_>>()),
            "header_names": event
                .get("headers")
                .and_then(Value::as_object)
                .map(|headers| headers.keys().cloned().collect::<Vec<_>>()),
        }),
        "response.completed" => {
            let response = event.get("response").unwrap_or(event);
            json!({
                "type": kind,
                "id": response.get("id"),
                "usage": response.get("usage"),
                "output": response.get("output"),
            })
        }
        "codex.rate_limits" => json!({"type": kind}),
        _ => event.clone(),
    };
    append(json!({"dir": "recv", "transport": transport, "thread_id": thread_id, "event": event}));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_new_log_file_is_private_to_its_owner() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("roder-wire-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("wire.jsonl");
        let _ = std::fs::remove_file(&path);
        writeln!(open_private(&path).unwrap(), "{{}}").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(mode & 0o777, 0o600);
    }
}
