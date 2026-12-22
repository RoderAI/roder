//! Rebuilds a thread's `metadata.json` when it no longer parses, so one damaged
//! thread cannot block listing, resuming, or starting every other thread.

use std::fmt;
use std::path::Path;

use anyhow::Context;
use roder_api::events::ThreadId;
use roder_api::thread::ThreadMetadata;
use serde::Deserializer;
use serde::de::{MapAccess, Visitor};
use serde_json::{Map, Value};
use time::OffsetDateTime;
use tokio::io::AsyncWriteExt;

use super::JsonlThreadStore;

/// Losing one of these would silently widen what a thread may do or move its
/// tools to another machine, so a rebuild must not drop one it can see.
const RESTRICTION_FIELDS: [&str; 3] = ["tool_allowlist", "runner_binding", "runner_destination"];

/// Derived from the directory or the event log, which outrank a damaged file.
const DERIVED_FIELDS: [&str; 2] = ["thread_id", "message_count"];

const MAX_BACKUPS: u32 = 100;

impl JsonlThreadStore {
    /// Keeps the damaged bytes beside the original, then returns metadata
    /// rebuilt from the event log plus every field that is still readable.
    /// Fails, changing nothing, when what is lost cannot be rebuilt safely.
    /// The caller writes the result.
    pub(super) async fn recover_corrupt_metadata(
        &self,
        dir: &Path,
        thread_id: &ThreadId,
        damaged: &[u8],
        fallback_timestamp: OffsetDateTime,
    ) -> anyhow::Result<ThreadMetadata> {
        let inferred = self
            .infer_metadata_from_thread_dir(dir, thread_id, None, fallback_timestamp)
            .await?;
        let metadata = restore_readable_fields(inferred, damaged)?;
        back_up(dir, damaged).await?;
        Ok(metadata)
    }
}

fn restore_readable_fields(
    inferred: ThreadMetadata,
    damaged: &[u8],
) -> anyhow::Result<ThreadMetadata> {
    let readable = readable_fields(damaged);
    let mut metadata = inferred;
    let mut restored = Vec::new();
    for (key, value) in readable {
        if DERIVED_FIELDS.contains(&key.as_str()) {
            continue;
        }
        let Value::Object(mut fields) = serde_json::to_value(&metadata)? else {
            anyhow::bail!("thread metadata is not an object");
        };
        fields.insert(key.clone(), value);
        if let Ok(candidate) = serde_json::from_value(Value::Object(fields)) {
            metadata = candidate;
            restored.push(key);
        }
    }
    // The event log does not record it, and a guess would let a resumed thread
    // work on the wrong project.
    anyhow::ensure!(
        restored.iter().any(|key| key == "workspace"),
        "its workspace can no longer be read"
    );
    let text = String::from_utf8_lossy(damaged);
    for field in RESTRICTION_FIELDS {
        anyhow::ensure!(
            restored.iter().any(|key| key == field) || !text.contains(&format!("\"{field}\"")),
            "its {field} can no longer be read"
        );
    }
    Ok(metadata)
}

/// Every complete top-level field before the damage.
fn readable_fields(data: &[u8]) -> Map<String, Value> {
    struct Fields<'a>(&'a mut Map<String, Value>);

    impl<'de> Visitor<'de> for Fields<'_> {
        type Value = ();

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("thread metadata")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
            while let Some((key, value)) = map.next_entry()? {
                self.0.insert(key, value);
            }
            Ok(())
        }
    }

    let mut fields = Map::new();
    // The error is the damage itself; the fields read before it are the result.
    let _ = serde_json::Deserializer::from_slice(data).deserialize_map(Fields(&mut fields));
    fields
}

async fn back_up(dir: &Path, damaged: &[u8]) -> anyhow::Result<()> {
    for attempt in 0..MAX_BACKUPS {
        let path = dir.join(match attempt {
            0 => "metadata.json.corrupt".to_string(),
            n => format!("metadata.json.corrupt.{n}"),
        });
        let opened = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .await;
        match opened {
            Ok(mut file) => {
                file.write_all(damaged)
                    .await
                    .with_context(|| format!("write {}", path.display()))?;
                return file
                    .sync_all()
                    .await
                    .with_context(|| format!("sync {}", path.display()));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if tokio::fs::read(&path).await.is_ok_and(|old| old == damaged) {
                    return Ok(());
                }
            }
            Err(error) => return Err(error).with_context(|| format!("create {}", path.display())),
        }
    }
    anyhow::bail!("too many damaged metadata copies in {}", dir.display())
}
