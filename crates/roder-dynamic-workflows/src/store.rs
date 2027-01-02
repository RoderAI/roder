//! Runs and remembered approvals on disk.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use roder_api::dynamic_workflows::{WorkflowRun, WorkflowRunStatus};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use time::OffsetDateTime;

use crate::journal::Journal;

#[derive(Debug, Clone)]
pub(crate) struct Store {
    root: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Consent {
    #[serde(default, with = "time::serde::rfc3339::option")]
    expires_at: Option<OffsetDateTime>,
}

impl Store {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn run_dir(&self, run_id: &str) -> anyhow::Result<PathBuf> {
        anyhow::ensure!(
            !run_id.is_empty()
                && run_id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'),
            "unknown workflow run {run_id:?}"
        );
        Ok(self.root.join("runs").join(run_id))
    }

    /// Takes the run for this process.
    pub fn open_journal(&self, run_id: &str) -> anyhow::Result<Journal> {
        let dir = self.run_dir(run_id)?;
        fs::create_dir_all(&dir)?;
        Journal::open(&dir.join("journal.jsonl"))
    }

    pub fn save_run(&self, run: &WorkflowRun) -> anyhow::Result<()> {
        write_json(&self.run_dir(&run.run_id)?.join("run.json"), run)
    }

    pub fn load_run(&self, run_id: &str) -> anyhow::Result<WorkflowRun> {
        let path = self.run_dir(run_id)?.join("run.json");
        let mut run: WorkflowRun =
            read_json(&path)?.ok_or_else(|| anyhow::anyhow!("unknown workflow run {run_id:?}"))?;
        // Nobody holds the journal of a run whose process is gone.
        if matches!(
            run.status,
            WorkflowRunStatus::Running | WorkflowRunStatus::Paused
        ) && self.open_journal(run_id).is_ok()
        {
            run.status = WorkflowRunStatus::Interrupted;
            run.pause_reason = None;
        }
        Ok(run)
    }

    pub fn load_runs(&self) -> Vec<WorkflowRun> {
        fs::read_dir(self.root.join("runs"))
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter_map(|run_id| self.load_run(&run_id).ok())
            .collect()
    }

    pub fn remember_consent(
        &self,
        script_hash: &str,
        workspace: &str,
        ttl_seconds: Option<u64>,
    ) -> anyhow::Result<()> {
        let now = OffsetDateTime::now_utc();
        let expires_at = ttl_seconds
            .map(|seconds| {
                i64::try_from(seconds)
                    .ok()
                    .and_then(|seconds| now.checked_add(time::Duration::seconds(seconds)))
                    .ok_or_else(|| anyhow::anyhow!("consent_ttl_seconds is too large"))
            })
            .transpose()?;
        // Two Roder processes may approve at once; neither may lose the other's.
        fs::create_dir_all(&self.root)?;
        let lock = fs::File::create(self.root.join("approvals.lock"))?;
        lock.lock()?;
        let mut consents = self.consents()?;
        consents.retain(|_, consent| consent.expires_at.is_none_or(|at| at > now));
        consents.insert(consent_key(script_hash, workspace), Consent { expires_at });
        write_json(&self.root.join("approvals.json"), &consents)
    }

    /// Whether the user always allows this exact script in this workspace.
    pub fn has_consent(&self, script_hash: &str, workspace: &str) -> bool {
        let now = OffsetDateTime::now_utc();
        self.consents().is_ok_and(|consents| {
            consents
                .get(&consent_key(script_hash, workspace))
                .is_some_and(|consent| consent.expires_at.is_none_or(|at| at > now))
        })
    }

    fn consents(&self) -> anyhow::Result<BTreeMap<String, Consent>> {
        Ok(read_json(&self.root.join("approvals.json"))?.unwrap_or_default())
    }
}

fn consent_key(script_hash: &str, workspace: &str) -> String {
    format!("{script_hash} {workspace}")
}

fn read_json<T: DeserializeOwned>(path: &Path) -> anyhow::Result<Option<T>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Replaces the file in one step, readable only by this user: runs hold
/// prompts and answers.
fn write_json(path: &Path, value: &impl Serialize) -> anyhow::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(&serde_json::to_vec(value)?)?;
    file.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consent_covers_one_script_in_one_workspace_until_it_expires() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().into());
        store.remember_consent("hash", "/repo", None).unwrap();
        store.remember_consent("brief", "/repo", Some(0)).unwrap();
        assert!(store.has_consent("hash", "/repo"));
        assert!(!store.has_consent("hash", "/other"));
        assert!(!store.has_consent("edited", "/repo"));
        assert!(!store.has_consent("brief", "/repo"));
        let endless = store.remember_consent("hash", "/repo", Some(u64::MAX));
        assert!(endless.is_err());
    }

    #[test]
    fn run_ids_cannot_leave_the_store() {
        let store = Store::new("/tmp/none".into());
        for id in ["../x", "a/b", "", ".."] {
            assert!(store.load_run(id).is_err(), "{id}");
        }
    }
}
