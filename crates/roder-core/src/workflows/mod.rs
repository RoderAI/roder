//! Dynamic workflows for this runtime: finding, approving, running, and
//! reporting back to the conversation that started them.

mod agents;
#[cfg(test)]
mod tests;
mod tool;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::ensure;
use roder_api::dynamic_workflows::*;
use roder_api::events::{RoderEvent, ThreadId, TurnId};
use roder_api::thread::validate_thread_workspace;
use roder_dynamic_workflows::{
    NewWorkflowRun, WorkflowCheck, WorkflowHost, WorkflowLibrary, WorkflowListing, WorkflowManager,
    check_workflow, parse_workflow_script,
};
use time::OffsetDateTime;

use crate::runtime::{Runtime, StartTurnRequest};
pub(crate) use tool::{contribute_tools, is_workflow_tool, starts_workflow};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeDynamicWorkflowConfig {
    pub enabled: bool,
    pub limits: WorkflowRunLimits,
    /// Relative to each conversation's workspace.
    pub workspace_dir: PathBuf,
    pub user_dir: Option<PathBuf>,
    /// Holds runs and remembered approvals.
    pub data_dir: Option<PathBuf>,
    /// Ask before running a workflow file from the project.
    pub require_approval: bool,
    pub allow_always: bool,
    pub consent_ttl_seconds: Option<u64>,
    /// Whether the model may leave a workflow running. Off for one-shot runs,
    /// which exit when the turn ends.
    pub background: bool,
}

impl Default for RuntimeDynamicWorkflowConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            limits: WorkflowRunLimits::default(),
            workspace_dir: ".agents/workflows".into(),
            user_dir: None,
            data_dir: None,
            require_approval: true,
            allow_always: true,
            consent_ttl_seconds: None,
            background: true,
        }
    }
}

impl RuntimeDynamicWorkflowConfig {
    fn data_dir(&self) -> PathBuf {
        self.data_dir.clone().unwrap_or_else(|| {
            let teams = crate::teams::default_team_data_dir();
            teams.parent().unwrap_or(&teams).to_path_buf()
        })
    }

    pub(crate) fn manager(&self) -> WorkflowManager {
        WorkflowManager::new(self.data_dir().join("dynamic-workflows"))
    }

    fn library(&self, workspace: &Path) -> WorkflowLibrary {
        WorkflowLibrary {
            workspace_dir: workspace.join(&self.workspace_dir),
            user_dir: self
                .user_dir
                .clone()
                .unwrap_or_else(|| self.data_dir().join("workflows")),
        }
    }
}

#[derive(Debug, Clone)]
pub struct StartWorkflowRequest {
    pub thread_id: Option<ThreadId>,
    pub turn_id: Option<TurnId>,
    /// Defaults to the thread's workspace.
    pub workspace: Option<String>,
    pub script: WorkflowSelection,
    pub arguments: serde_json::Value,
    pub agent_budget: Option<u32>,
}

#[derive(Debug, Clone)]
pub enum WorkflowSelection {
    Named(String),
    /// The text of a workflow file that has not been saved.
    Source(String),
}

impl Runtime {
    fn workflow_host(self: &Arc<Self>) -> Arc<dyn WorkflowHost> {
        Arc::new(agents::RuntimeWorkflowHost(Arc::downgrade(self)))
    }

    async fn workflow_config(&self) -> anyhow::Result<RuntimeDynamicWorkflowConfig> {
        let config = self.status().await.dynamic_workflows;
        ensure!(
            config.enabled,
            "workflows are turned off ([dynamic_workflows] enabled = false)"
        );
        Ok(config)
    }

    async fn workflow_workspace(
        &self,
        workspace: Option<String>,
        thread_id: Option<&ThreadId>,
    ) -> anyhow::Result<String> {
        match (workspace, thread_id) {
            (Some(workspace), _) => validate_thread_workspace(&workspace),
            (None, Some(thread_id)) => self.workspace_for_thread(thread_id).await,
            (None, None) => Ok(self.workspace().display().to_string()),
        }
    }

    pub async fn workflow_library(
        &self,
        workspace: Option<String>,
    ) -> anyhow::Result<WorkflowLibrary> {
        let workspace = self.workflow_workspace(workspace, None).await?;
        let config = self.status().await.dynamic_workflows;
        Ok(config.library(Path::new(&workspace)))
    }

    pub async fn list_workflow_scripts(
        &self,
        workspace: Option<String>,
    ) -> anyhow::Result<WorkflowListing> {
        Ok(self.workflow_library(workspace).await?.list())
    }

    /// Runs a script against sample answers, without starting agents.
    pub async fn check_workflow_script(
        &self,
        workspace: Option<String>,
        script: WorkflowSelection,
        arguments: &serde_json::Value,
    ) -> anyhow::Result<(WorkflowScript, WorkflowCheck)> {
        let script = match script {
            WorkflowSelection::Named(name) => {
                self.workflow_library(workspace).await?.find(&name)?
            }
            WorkflowSelection::Source(source) => {
                parse_workflow_script(&source, WorkflowScriptSourceKind::Generated, None)?
            }
        };
        let check = check_workflow(&script, arguments).await?;
        Ok((script, check))
    }

    async fn new_workflow_run(&self, request: StartWorkflowRequest) -> anyhow::Result<WorkflowRun> {
        let config = self.workflow_config().await?;
        let workspace = self
            .workflow_workspace(request.workspace, request.thread_id.as_ref())
            .await?;
        let mut limits = config.limits.clone();
        if let Some(budget) = request.agent_budget {
            limits.max_agents_per_run = budget;
        }
        let script = match &request.script {
            WorkflowSelection::Named(name) => config.library(Path::new(&workspace)).find(name)?,
            WorkflowSelection::Source(source) => {
                let script =
                    parse_workflow_script(source, WorkflowScriptSourceKind::Generated, None)?;
                // Nobody has run this text before, so find its mistakes while
                // they are still free.
                check_workflow(&script, &request.arguments)
                    .await
                    .map_err(|error| {
                        error.context("the workflow failed a dry run with sample answers")
                    })?;
                script
            }
        };
        NewWorkflowRun {
            thread_id: request.thread_id,
            turn_id: request.turn_id,
            workspace,
            script,
            arguments: request.arguments,
            limits,
        }
        .into_run()
    }

    /// Starts a workflow the user asked for. Scripts that came with the project,
    /// or were never saved, wait for approval first; see `approve_workflow`.
    pub async fn start_workflow(
        self: &Arc<Self>,
        request: StartWorkflowRequest,
    ) -> anyhow::Result<WorkflowRun> {
        let run = self.new_workflow_run(request).await?;
        let config = self.workflow_config().await?;
        let trusted = matches!(
            run.script.source.kind,
            WorkflowScriptSourceKind::BuiltIn | WorkflowScriptSourceKind::User
        );
        if trusted || !config.require_approval || self.workflows.has_consent(&run) {
            return self.workflows.start(self.workflow_host(), run, true);
        }
        self.request_workflow_approval(run.clone()).await;
        Ok(run)
    }

    async fn request_workflow_approval(&self, run: WorkflowRun) {
        self.workflows.add_draft(run.clone());
        self.emit(RoderEvent::WorkflowApprovalRequested(
            WorkflowApprovalRequested {
                run_id: run.run_id.clone(),
                thread_id: run.thread_id.clone(),
                turn_id: run.turn_id.clone(),
                approval_id: approval_id(&run.run_id),
                run,
                timestamp: OffsetDateTime::now_utc(),
            },
        ))
        .await;
    }

    pub async fn approve_workflow(
        self: &Arc<Self>,
        run_id: &str,
        decision: WorkflowApprovalDecision,
        reason: Option<String>,
    ) -> anyhow::Result<WorkflowRun> {
        let config = self.workflow_config().await?;
        let draft = self.workflows.take_draft(run_id)?;
        let mut run = draft.clone();
        let approval = WorkflowApproval {
            approval_id: approval_id(run_id),
            decision,
            reason,
            decided_at: OffsetDateTime::now_utc(),
        };
        run.approval = Some(approval.clone());
        macro_rules! decided {
            ($event:ident) => {
                RoderEvent::$event($event {
                    run_id: run.run_id.clone(),
                    thread_id: run.thread_id.clone(),
                    turn_id: run.turn_id.clone(),
                    approval,
                    timestamp: OffsetDateTime::now_utc(),
                })
            };
        }
        if decision == WorkflowApprovalDecision::Deny {
            run.status = WorkflowRunStatus::Stopped;
            run.completed_at = Some(OffsetDateTime::now_utc());
            self.emit(decided!(WorkflowRunDenied)).await;
            return Ok(run);
        }
        let always = decision == WorkflowApprovalDecision::AlwaysForScriptAndWorkspace;
        if always
            && config.allow_always
            && let Err(error) = self
                .workflows
                .remember_consent(&run, config.consent_ttl_seconds)
        {
            self.request_workflow_approval(draft).await;
            return Err(error);
        }
        // Before the start: a short run can end before `start` returns.
        self.emit(decided!(WorkflowRunApproved)).await;
        let started = self.workflows.start(self.workflow_host(), run, true);
        if started.is_err() {
            // Nothing ran, so the user can approve it again.
            self.request_workflow_approval(draft).await;
        }
        started
    }

    pub async fn resume_workflow(
        self: &Arc<Self>,
        run_id: &str,
        agent_budget: Option<u32>,
    ) -> anyhow::Result<WorkflowRun> {
        self.workflow_config().await?;
        self.workflows
            .resume(self.workflow_host(), run_id, agent_budget)
            .await
    }

    /// Hands a finished run's report to the conversation that started it: into
    /// its current turn, or as a new one.
    async fn report_workflow(
        self: &Arc<Self>,
        thread_id: &ThreadId,
        run: &WorkflowRun,
    ) -> anyhow::Result<()> {
        let mut request = match self.thread_events.last_request(thread_id).await {
            Some(request) => request,
            None => {
                let selection = self
                    .selection_mode_for_thread(thread_id)
                    .await?
                    .map(|mode| mode.concrete_selection());
                StartTurnRequest {
                    thread_id: thread_id.clone(),
                    message: String::new(),
                    images: Vec::new(),
                    provider_override: selection
                        .as_ref()
                        .map(|selection| selection.provider.clone()),
                    model_override: selection.map(|selection| selection.model),
                    reasoning_override: None,
                    workspace: run.workspace.clone(),
                    instructions: crate::default_instructions(),
                    developer_context: None,
                    task_ledger_required: false,
                    service_tier_override: None,
                }
            }
        };
        request.message = report_message(run);
        self.start_turn(request).await?;
        Ok(())
    }
}

fn report_message(run: &WorkflowRun) -> String {
    let name = &run.script.name;
    let (outcome, text) = match &run.report {
        Some(report) => ("finished", report.as_str()),
        None => ("failed", run.error.as_deref().unwrap_or_default()),
    };
    // Only the model's own calls carry a turn.
    let origin = if run.turn_id.is_some() {
        "you started".to_string()
    } else {
        let arguments = match &run.arguments {
            serde_json::Value::Null => String::new(),
            arguments => match arguments["query"].as_str() {
                Some(query) => format!(" {query}"),
                None => format!(" {arguments}"),
            },
        };
        format!("the user started with `/{name}{arguments}`")
    };
    format!(
        "[Workflow {name} {outcome} | {}]\nThis is the result of the background workflow {origin}. \
         It is not a new request. If work was waiting for it, carry on with that. Otherwise pass \
         the result on to the user as it stands, without looking into it further.\n\n{text}",
        run.run_id
    )
}

pub fn approval_id(run_id: &str) -> String {
    format!("approval-{run_id}")
}
