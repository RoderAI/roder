use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, ensure};
use roder_api::backend::{BackendHistoryTurn, BackendThreadSnapshot, BackendThreadSummary};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

const MAX_RECORD_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Record {
    pub id: Uuid,
    pub cwd: PathBuf,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    pub preview: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub archived: bool,
    pub native: Option<NativeSession>,
}

#[derive(Clone, Deserialize, Serialize, PartialEq)]
pub(crate) struct NativeSession {
    pub session_id: Uuid,
    pub transcript_path: PathBuf,
}

impl Record {
    pub fn new(cwd: PathBuf, model: String) -> Self {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        Self {
            id: Uuid::new_v4(),
            cwd,
            model,
            effort: None,
            preview: String::new(),
            created_at: now,
            updated_at: now,
            archived: false,
            native: None,
        }
    }

    pub fn snapshot(&self) -> BackendThreadSnapshot {
        BackendThreadSnapshot {
            reasoning: Some(self.effort.clone().unwrap_or_else(|| "auto".into())),
            preview: self.preview.clone(),
            cwd: self.cwd.to_string_lossy().into_owned(),
            created_at: self.created_at,
            updated_at: self.updated_at,
            ..Default::default()
        }
    }
}

pub(crate) struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn lock(&self, id: Uuid) -> anyhow::Result<File> {
        std::fs::create_dir_all(&self.root)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.root.join(format!("{id}.lock")))?;
        lock.try_lock().map_err(|err| {
            anyhow::anyhow!("cannot take ownership of Claude Code thread {id}: {err}")
        })?;
        Ok(lock)
    }

    pub fn read(&self, id: Uuid) -> anyhow::Result<Record> {
        let record: Record =
            read_json(&self.path(id)).with_context(|| format!("open Claude Code thread {id}"))?;
        ensure!(record.id == id, "Claude Code thread record ID mismatch");
        Ok(record)
    }

    pub fn save(&self, record: &Record) -> anyhow::Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(&self.root)?;
        serde_json::to_writer(file.as_file_mut(), record)?;
        file.as_file_mut().flush()?;
        file.persist(self.path(record.id))?;
        Ok(())
    }

    pub fn list(&self, limit: Option<usize>) -> anyhow::Result<Vec<BackendThreadSummary>> {
        let directory = match std::fs::read_dir(&self.root) {
            Ok(directory) => directory,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };
        let mut threads = Vec::new();
        for entry in directory {
            let path = entry?.path();
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let Some(id) = path
                .file_stem()
                .and_then(|name| Uuid::parse_str(&name.to_string_lossy()).ok())
            else {
                continue;
            };
            let record = self.read(id)?;
            if !record.archived {
                threads.push(BackendThreadSummary {
                    id: id.to_string(),
                    model: record.model.clone(),
                    snapshot: record.snapshot(),
                });
            }
        }
        threads.sort_by_key(|thread| std::cmp::Reverse(thread.snapshot.updated_at));
        threads.truncate(limit.unwrap_or(usize::MAX));
        Ok(threads)
    }

    pub fn save_turn(&self, thread: Uuid, turn: &BackendHistoryTurn) -> anyhow::Result<()> {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.history_path(thread))?;
        let mut entry = serde_json::to_vec(turn)?;
        entry.push(b'\n');
        file.write_all(&entry)?;
        file.sync_data()?;
        Ok(())
    }

    pub fn history(&self, thread: Uuid) -> anyhow::Result<Vec<BackendHistoryTurn>> {
        const HISTORY_BYTES: u64 = 8 * 1024 * 1024;
        let mut file = match File::open(self.history_path(thread)) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };
        let start = file.metadata()?.len().saturating_sub(HISTORY_BYTES);
        file.seek(SeekFrom::Start(start))?;
        let mut reader = BufReader::new(file.take(HISTORY_BYTES));
        if start > 0 {
            reader.skip_until(b'\n')?;
        }
        let mut turns: Vec<BackendHistoryTurn> = Vec::new();
        for line in reader.lines() {
            if let Ok(mut turn) = serde_json::from_str::<BackendHistoryTurn>(&line?) {
                if turn.status == "inProgress" {
                    turn.status = "interrupted".into();
                }
                if let Some(existing) = turns.iter_mut().find(|existing| existing.id == turn.id) {
                    *existing = turn;
                } else {
                    turns.push(turn);
                }
            }
        }
        Ok(turns)
    }

    fn history_path(&self, id: Uuid) -> PathBuf {
        self.root.join(format!("{id}.turns.jsonl"))
    }

    fn path(&self, id: Uuid) -> PathBuf {
        self.root.join(format!("{id}.json"))
    }
}

pub(crate) fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> anyhow::Result<T> {
    Ok(serde_json::from_reader(BufReader::new(
        File::open(path)?.take(MAX_RECORD_BYTES),
    ))?)
}
