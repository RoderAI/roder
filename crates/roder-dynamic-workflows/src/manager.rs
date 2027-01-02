//! Every workflow run this process knows about.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{bail, ensure};
use roder_api::dynamic_workflows::*;
use roder_api::events::{ThreadId, TurnId};
use serde_json::Value;
use time::OffsetDateTime;

use crate::host::WorkflowHost;
use crate::phases;
use crate::run::{ActiveRun, agent_id};
use crate::store::Store;

pub struct WorkflowManager {
    store: Store,
    /// Waiting for approval. Forgotten when Roder exits.
    drafts: Mutex<HashMap<WorkflowRunId, WorkflowRun>>,
    active: Mutex<HashMap<WorkflowRunId, Arc<ActiveRun>>>,
}

#[derive(Debug, Clone)]
pub struct NewWorkflowRun {
    pub thread_id: Option<ThreadId>,
    pub turn_id: Option<TurnId>,
    pub workspace: String,
    pub script: WorkflowScript,
    pub arguments: Value,
    pub limits: WorkflowRunLimits,
}

impl NewWorkflowRun {
    pub fn into_run(self) -> anyhow::Result<WorkflowRun> {
        validate_budget(self.limits.max_agents_per_run)?;
        Ok(WorkflowRun {
            run_id: uuid::Uuid::new_v4().to_string(),
            thread_id: self.thread_id,
            turn_id: self.turn_id,
            workspace: self.workspace,
            phases: phases::initial(&self.script),
            script: self.script,
            arguments: self.arguments,
            status: WorkflowRunStatus::AwaitingApproval,
            limits: self.limits,
            agents: Vec::new(),
            approval: None,
            pause_reason: None,
            report: None,
            error: None,
            created_at: OffsetDateTime::now_utc(),
            started_at: None,
            completed_at: None,
        })
    }
}

impl WorkflowManager {
    /// `root` holds the saved runs and approvals.
    pub fn new(root: PathBuf) -> Self {
        Self {
            store: Store::new(root),
            drafts: Mutex::default(),
            active: Mutex::default(),
        }
    }

    pub fn has_consent(&self, run: &WorkflowRun) -> bool {
        self.store.has_consent(&run.script.hash, &run.workspace)
    }

    pub fn remember_consent(
        &self,
        run: &WorkflowRun,
        ttl_seconds: Option<u64>,
    ) -> anyhow::Result<()> {
        self.store
            .remember_consent(&run.script.hash, &run.workspace, ttl_seconds)
    }

    pub fn add_draft(&self, run: WorkflowRun) {
        lock(&self.drafts).insert(run.run_id.clone(), run);
    }

    pub fn take_draft(&self, run_id: &str) -> anyhow::Result<WorkflowRun> {
        lock(&self.drafts)
            .remove(run_id)
            .ok_or_else(|| anyhow::anyhow!("workflow {run_id:?} is not waiting for approval"))
    }

    /// Starts a run. With `notify`, the host hears when it ends.
    pub fn start(
        &self,
        host: Arc<dyn WorkflowHost>,
        mut run: WorkflowRun,
        notify: bool,
    ) -> anyhow::Result<WorkflowRun> {
        run.status = WorkflowRunStatus::Running;
        run.started_at = Some(OffsetDateTime::now_utc());
        self.launch(host, run, notify)
    }

    fn launch(
        &self,
        host: Arc<dyn WorkflowHost>,
        mut run: WorkflowRun,
        notify: bool,
    ) -> anyhow::Result<WorkflowRun> {
        let journal = self.store.open_journal(&run.run_id)?;
        let answered: Vec<_> = journal.answered().map(agent_id).collect();
        run.agents
            .retain(|agent| answered.contains(&agent.agent_id));
        phases::refresh(&mut run, false);
        self.store.save_run(&run)?;
        let mut active = lock(&self.active);
        active.retain(|_, run| !run.snapshot().status.is_final());
        let entry = ActiveRun::new(
            host,
            self.store.clone(),
            run.clone(),
            answered.len() as u32,
            notify,
        );
        active.insert(run.run_id.clone(), entry.clone());
        tokio::spawn(entry.drive(journal));
        Ok(run)
    }

    /// Continues a paused run, or one whose process is gone.
    pub async fn resume(
        &self,
        host: Arc<dyn WorkflowHost>,
        run_id: &str,
        agent_budget: Option<u32>,
    ) -> anyhow::Result<WorkflowRun> {
        if let Some(budget) = agent_budget {
            validate_budget(budget)?;
        }
        if let Some(active) = self.active(run_id) {
            active.resume(agent_budget).await?;
            return Ok(active.snapshot());
        }
        let mut run = self.store.load_run(run_id)?;
        match run.status {
            WorkflowRunStatus::Interrupted => {}
            status if status.is_final() => bail!("the workflow has ended; start it again"),
            _ => bail!("another Roder process is running this workflow"),
        }
        run.status = WorkflowRunStatus::Running;
        if let Some(budget) = agent_budget {
            run.limits.max_agents_per_run = budget;
        }
        self.launch(host, run, true)
    }

    pub async fn pause(&self, run_id: &str, reason: Option<String>) -> anyhow::Result<WorkflowRun> {
        let active = self.require_active(run_id)?;
        active
            .pause(reason.unwrap_or_else(|| "You paused it.".to_string()))
            .await?;
        Ok(active.snapshot())
    }

    pub async fn stop(&self, run_id: &str) -> anyhow::Result<WorkflowRun> {
        let active = self.require_active(run_id)?;
        active.stop()?;
        Ok(active.wait().await)
    }

    /// Waits for a run to end, however long that takes.
    pub async fn wait(&self, run_id: &str) -> anyhow::Result<WorkflowRun> {
        match self.active(run_id) {
            Some(active) => Ok(active.wait().await),
            None => self.get(run_id),
        }
    }

    /// Waits for a run to end or pause. One that pauses will report to the host
    /// when it does end, since the caller stops waiting.
    pub async fn wait_or_pause(&self, run_id: &str) -> anyhow::Result<WorkflowRun> {
        let Some(active) = self.active(run_id) else {
            return self.get(run_id);
        };
        let run = active.wait_or_pause().await;
        if run.status == WorkflowRunStatus::Paused {
            active.notify();
        }
        Ok(run)
    }

    pub fn get(&self, run_id: &str) -> anyhow::Result<WorkflowRun> {
        if let Some(active) = self.active(run_id) {
            return Ok(active.snapshot());
        }
        if let Some(draft) = lock(&self.drafts).get(run_id) {
            return Ok(draft.clone());
        }
        self.store.load_run(run_id)
    }

    /// Runs in a workspace, newest first.
    pub fn list(&self, workspace: &str) -> Vec<WorkflowRun> {
        let mut runs: Vec<_> = lock(&self.active)
            .values()
            .map(|active| active.snapshot())
            .chain(lock(&self.drafts).values().cloned())
            .collect();
        for saved in self.store.load_runs() {
            if !runs.iter().any(|run| run.run_id == saved.run_id) {
                runs.push(saved);
            }
        }
        runs.retain(|run| run.workspace == workspace);
        runs.sort_by_key(|run| std::cmp::Reverse(run.created_at));
        runs
    }

    /// Whether a thread belongs to an agent of a live run.
    pub fn is_agent_thread(&self, thread_id: &str) -> bool {
        lock(&self.active).values().any(|active| {
            let run = active.snapshot();
            !run.status.is_final()
                && run
                    .agents
                    .iter()
                    .any(|agent| agent.thread_id.as_deref() == Some(thread_id))
        })
    }

    fn active(&self, run_id: &str) -> Option<Arc<ActiveRun>> {
        lock(&self.active).get(run_id).cloned()
    }

    fn require_active(&self, run_id: &str) -> anyhow::Result<Arc<ActiveRun>> {
        if let Some(active) = self.active(run_id) {
            return Ok(active);
        }
        let status = self.get(run_id)?.status;
        ensure!(
            status != WorkflowRunStatus::Running && status != WorkflowRunStatus::Paused,
            "another Roder process is running this workflow"
        );
        bail!("the workflow is not running")
    }
}

fn validate_budget(budget: u32) -> anyhow::Result<()> {
    ensure!(
        (1..=MAX_WORKFLOW_AGENTS).contains(&budget),
        "the agent budget must be from 1 to {MAX_WORKFLOW_AGENTS}"
    );
    Ok(())
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
