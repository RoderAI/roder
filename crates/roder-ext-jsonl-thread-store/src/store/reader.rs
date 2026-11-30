use std::path::Path;

use anyhow::Context;
use roder_api::events::{EventEnvelope, ThreadId};
use roder_api::extension_state::ExtensionStateRecord;
use roder_api::lifecycle::turn_lifecycle_corruption_marker;
use roder_api::thread::ThreadItemEvent;
use serde::de::DeserializeOwned;
use tokio::fs;
use tokio::io::{AsyncBufReadExt, BufReader};

use super::JsonlThreadStore;

impl JsonlThreadStore {
    pub(super) async fn load_events(
        &self,
        thread_id: &ThreadId,
    ) -> anyhow::Result<Vec<EventEnvelope>> {
        let file_path = self.thread_dir(thread_id).join("events.jsonl");
        read_jsonl_records(&file_path, "event").await
    }

    pub(super) async fn load_item_events(
        &self,
        thread_id: &ThreadId,
    ) -> anyhow::Result<Vec<ThreadItemEvent>> {
        let file_path = self.thread_dir(thread_id).join("item_events.jsonl");
        read_jsonl_records(&file_path, "item event").await
    }

    pub(super) async fn read_extension_states(
        &self,
        thread_id: &ThreadId,
    ) -> anyhow::Result<Vec<ExtensionStateRecord>> {
        let file_path = self.thread_dir(thread_id).join("extension_state.jsonl");
        if !file_path.exists() {
            return Ok(Vec::new());
        }
        let file = fs::File::open(&file_path)
            .await
            .with_context(|| format!("open extension state log {}", file_path.display()))?;
        let mut reader = BufReader::new(file);
        let mut raw_line = Vec::new();
        let mut records = Vec::new();
        let mut line_number = 0usize;
        let mut corrupt_record_count = 0usize;

        loop {
            raw_line.clear();
            let bytes_read = reader
                .read_until(b'\n', &mut raw_line)
                .await
                .with_context(|| format!("read extension state log {}", file_path.display()))?;
            if bytes_read == 0 {
                break;
            }
            line_number += 1;
            let trimmed = trim_line_bytes(&raw_line);
            if trimmed.is_empty() {
                continue;
            }
            let Ok(line) = std::str::from_utf8(trimmed) else {
                corrupt_record_count = corrupt_record_count.saturating_add(1);
                continue;
            };
            let mut stream =
                serde_json::Deserializer::from_str(line).into_iter::<ExtensionStateRecord>();
            let mut saw_record = false;
            for item in &mut stream {
                match item {
                    Ok(record) => {
                        saw_record = true;
                        records.push(record);
                    }
                    Err(error) => {
                        corrupt_record_count = corrupt_record_count.saturating_add(1);
                        eprintln!(
                            "warning: skipped malformed extension state record in {}:{}: {error}",
                            file_path.display(),
                            line_number
                        );
                        break;
                    }
                }
            }
            if !saw_record && corrupt_record_count == 0 {
                corrupt_record_count = corrupt_record_count.saturating_add(1);
            }
        }
        if corrupt_record_count > 0 {
            records.push(turn_lifecycle_corruption_marker(
                thread_id.clone(),
                corrupt_record_count,
            ));
        }
        Ok(records)
    }
}

/// Reads newline-delimited JSON records, tolerating concatenated records on a
/// single line and safely ignoring an incomplete trailing write (a final line
/// lacking a terminating `\n` that fails UTF-8 or JSON decoding due to a crash
/// mid-write). Committed (newline-terminated) malformed lines return an error
/// naming the file path and 1-based line number.
async fn read_jsonl_records<T: DeserializeOwned>(
    file_path: &Path,
    label: &str,
) -> anyhow::Result<Vec<T>> {
    if !file_path.exists() {
        return Ok(Vec::new());
    }
    let file = fs::File::open(file_path)
        .await
        .with_context(|| format!("open {label} log {}", file_path.display()))?;
    let mut reader = BufReader::new(file);
    let mut raw_line = Vec::new();
    let mut records = Vec::new();
    let mut line_number = 0usize;

    loop {
        raw_line.clear();
        let bytes_read = reader
            .read_until(b'\n', &mut raw_line)
            .await
            .with_context(|| format!("read {label} log {}", file_path.display()))?;
        if bytes_read == 0 {
            break;
        }
        line_number += 1;
        let has_newline = raw_line.ends_with(b"\n");
        let trimmed = trim_line_bytes(&raw_line);
        if trimmed.is_empty() {
            continue;
        }
        let line = match std::str::from_utf8(trimmed) {
            Ok(line) => line,
            Err(_) if !has_newline => break,
            Err(error) => {
                return Err(error).with_context(|| {
                    format!(
                        "parse {label} record in {}:{}",
                        file_path.display(),
                        line_number
                    )
                });
            }
        };
        let stream = serde_json::Deserializer::from_str(line).into_iter::<T>();
        for item in stream {
            match item {
                Ok(record) => records.push(record),
                Err(_) if !has_newline => return Ok(records),
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!(
                            "parse {label} record in {}:{}",
                            file_path.display(),
                            line_number
                        )
                    });
                }
            }
        }
    }
    Ok(records)
}

fn trim_line_bytes(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|byte| !byte.is_ascii_whitespace())
        .map_or(start, |idx| idx + 1);
    &bytes[start..end]
}
