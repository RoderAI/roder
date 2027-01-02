//! The answers a run has received, in the order its script saw them.
//!
//! One JSON object per line, flushed to disk before the script continues. A
//! resumed run replays the file and then carries on live.

use std::collections::{BTreeMap, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use roder_api::dynamic_workflows::MAX_WORKFLOW_AGENTS;
use serde::{Deserialize, Serialize};

use crate::agent::AgentOutcome;

/// Stops a runaway run from filling the disk, or memory when it is resumed.
const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct Entry {
    pub seq: u64,
    pub request_hash: String,
    pub outcome: AgentOutcome,
}

/// Holds an exclusive lock on its file, so no second process can run or resume
/// the same workflow run.
#[derive(Debug, Default)]
pub(crate) struct Journal {
    file: Option<File>,
    bytes: u64,
    recorded: VecDeque<Entry>,
    /// Request hashes of calls still running.
    running: BTreeMap<u64, String>,
}

impl Journal {
    /// A journal that is never written, for dry runs.
    pub fn in_memory() -> Self {
        Self::default()
    }

    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let mut options = OpenOptions::new();
        options.create(true).truncate(false).read(true).write(true);
        // Answers can hold anything the agents read.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(path)?;
        if file.try_lock().is_err() {
            anyhow::bail!("another Roder process is running this workflow");
        }
        let bytes = file.metadata()?.len();
        anyhow::ensure!(bytes <= MAX_BYTES, "the saved run is too large to resume");
        let mut text = String::new();
        file.read_to_string(&mut text)?;
        // A crash can cut the last line short. Its answer never reached the
        // script, so drop it and let the agent run again.
        let complete = text.rfind('\n').map_or(0, |end| end + 1);
        let recorded = text[..complete]
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<VecDeque<Entry>, _>>()
            .map_err(|error| anyhow::anyhow!("the saved run is damaged: {error}"))?;
        anyhow::ensure!(
            recorded
                .iter()
                .all(|entry| entry.seq < u64::from(MAX_WORKFLOW_AGENTS)),
            "the saved run is damaged: it has an impossible agent number"
        );
        file.set_len(complete as u64)?;
        file.seek(SeekFrom::End(0))?;
        Ok(Self {
            file: Some(file),
            bytes: complete as u64,
            recorded,
            running: BTreeMap::new(),
        })
    }

    /// Calls that already have an answer.
    pub fn answered(&self) -> impl Iterator<Item = u64> + '_ {
        self.recorded.iter().map(|entry| entry.seq)
    }

    pub fn next_recorded(&mut self) -> Option<Entry> {
        self.recorded.pop_front()
    }

    pub fn expect(&mut self, seq: u64, request_hash: String) {
        self.running.insert(seq, request_hash);
    }

    pub fn record(&mut self, seq: u64, outcome: &AgentOutcome) -> anyhow::Result<()> {
        let entry = Entry {
            seq,
            request_hash: self.running.remove(&seq).unwrap_or_default(),
            outcome: outcome.clone(),
        };
        let Some(file) = &mut self.file else {
            return Ok(());
        };
        let mut line = serde_json::to_vec(&entry)?;
        line.push(b'\n');
        self.bytes += line.len() as u64;
        anyhow::ensure!(
            self.bytes <= MAX_BYTES,
            "the run's answers exceed {} MB",
            MAX_BYTES / 1024 / 1024
        );
        file.write_all(&line)?;
        file.sync_data()?;
        Ok(())
    }
}
