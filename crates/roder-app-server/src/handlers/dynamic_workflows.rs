//! `workflows/*`: dynamic workflow runs and the scripts behind them.

use anyhow::Context;
use roder_api::dynamic_workflows::{WorkflowRunStatus, WorkflowScriptSourceKind};
use roder_core::{StartWorkflowRequest, WorkflowSelection};
use roder_dynamic_workflows::workflow_arguments;
use roder_protocol::*;
use serde::Serialize;
use serde_json::Value;

use crate::router::RpcRouter;
use crate::server::{AppServer, internal_error};

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .typed("workflows/start", |s, p| {
            Box::pin(async move { reply(s.workflows_start(p).await) })
        })
        .typed("workflows/check", |s, p| {
            Box::pin(async move { reply(s.workflows_check(p).await) })
        })
        .typed("workflows/approve", |s, p| {
            Box::pin(async move { reply(s.workflows_approve(p).await) })
        })
        .typed("workflows/list", |s, p| {
            Box::pin(async move { reply(s.workflows_list(p).await) })
        })
        .typed("workflows/get", |s, p| {
            Box::pin(async move { reply(s.workflows_get(p).await) })
        })
        .typed("workflows/pause", |s, p| {
            Box::pin(async move { reply(s.workflows_pause(p).await) })
        })
        .typed("workflows/resume", |s, p| {
            Box::pin(async move { reply(s.workflows_resume(p).await) })
        })
        .typed("workflows/stop", |s, p| {
            Box::pin(async move { reply(s.workflows_stop(p).await) })
        })
        .typed("workflows/save", |s, p| {
            Box::pin(async move { reply(s.workflows_save(p).await) })
        })
        .typed("workflows/scripts/list", |s, p| {
            Box::pin(async move { reply(s.workflows_scripts_list(p).await) })
        })
        .typed("workflows/scripts/read", |s, p| {
            Box::pin(async move { reply(s.workflows_scripts_read(p).await) })
        })
        .typed("workflows/scripts/delete", |s, p| {
            Box::pin(async move { reply(s.workflows_scripts_delete(p).await) })
        });
}

fn reply(result: anyhow::Result<impl Serialize>) -> Result<Value, JsonRpcError> {
    result
        .and_then(|result| Ok(serde_json::to_value(result)?))
        .map_err(|error| internal_error(format!("{error:#}")))
}

fn selection(name: Option<String>, script: Option<String>) -> anyhow::Result<WorkflowSelection> {
    match (name, script) {
        (Some(name), None) => Ok(WorkflowSelection::Named(name)),
        (None, Some(script)) => Ok(WorkflowSelection::Source(script)),
        _ => anyhow::bail!("give either name or script"),
    }
}

fn arguments(value: Value) -> Value {
    match value {
        Value::String(text) => workflow_arguments(&text),
        value => value,
    }
}

impl AppServer {
    async fn workflows_start(
        &self,
        params: WorkflowsStartParams,
    ) -> anyhow::Result<WorkflowsStartResult> {
        let run = self
            .runtime
            .start_workflow(StartWorkflowRequest {
                thread_id: params.thread_id,
                turn_id: params.turn_id,
                workspace: params.workspace,
                script: selection(params.name, params.script)?,
                arguments: arguments(params.arguments),
                agent_budget: params.agent_budget,
            })
            .await?;
        Ok(WorkflowsStartResult {
            approval_required: run.status == WorkflowRunStatus::AwaitingApproval,
            run,
        })
    }

    async fn workflows_check(
        &self,
        params: WorkflowsCheckParams,
    ) -> anyhow::Result<WorkflowsCheckResult> {
        let (mut script, check) = self
            .runtime
            .check_workflow_script(
                params.workspace,
                selection(params.name, params.script)?,
                &arguments(params.arguments),
            )
            .await?;
        script.body = None;
        Ok(WorkflowsCheckResult {
            script,
            agents: check.agents,
        })
    }

    async fn workflows_approve(
        &self,
        params: WorkflowsApproveParams,
    ) -> anyhow::Result<WorkflowsApproveResult> {
        let run = self
            .runtime
            .approve_workflow(&params.run_id, params.decision, params.reason)
            .await?;
        Ok(WorkflowsApproveResult { run })
    }

    async fn workflows_list(
        &self,
        params: WorkflowsListParams,
    ) -> anyhow::Result<WorkflowsListResult> {
        let workspace = params
            .workspace
            .unwrap_or_else(|| self.runtime.workspace().display().to_string());
        let mut runs = self.runtime.workflows.list(&workspace);
        runs.retain(|run| {
            (params.include_ended || !run.status.is_final())
                && (params.thread_id.is_none() || run.thread_id == params.thread_id)
        });
        Ok(WorkflowsListResult {
            runs: runs.iter().map(|run| run.summary()).collect(),
        })
    }

    async fn workflows_get(
        &self,
        params: WorkflowsGetParams,
    ) -> anyhow::Result<WorkflowsGetResult> {
        let mut run = self.runtime.workflows.get(&params.run_id)?;
        if !params.include_script_body {
            run.script.body = None;
        }
        Ok(WorkflowsGetResult { run })
    }

    async fn workflows_pause(
        &self,
        params: WorkflowsPauseParams,
    ) -> anyhow::Result<WorkflowsPauseResult> {
        let run = self
            .runtime
            .workflows
            .pause(&params.run_id, params.reason)
            .await?;
        Ok(WorkflowsPauseResult { run })
    }

    async fn workflows_resume(
        &self,
        params: WorkflowsResumeParams,
    ) -> anyhow::Result<WorkflowsResumeResult> {
        let run = self
            .runtime
            .resume_workflow(&params.run_id, params.agent_budget)
            .await?;
        Ok(WorkflowsResumeResult { run })
    }

    async fn workflows_stop(
        &self,
        params: WorkflowsStopParams,
    ) -> anyhow::Result<WorkflowsStopResult> {
        let run = self.runtime.workflows.stop(&params.run_id).await?;
        Ok(WorkflowsStopResult { run })
    }

    async fn workflows_save(
        &self,
        params: WorkflowsSaveParams,
    ) -> anyhow::Result<WorkflowsSaveResult> {
        let run = self.runtime.workflows.get(&params.run_id)?;
        let kind = match params.scope {
            WorkflowsSaveScope::User => WorkflowScriptSourceKind::User,
            WorkflowsSaveScope::Workspace => WorkflowScriptSourceKind::Workspace,
        };
        let path = self
            .runtime
            .workflow_library(Some(run.workspace.clone()))
            .await?
            .save(&run.script, kind, params.overwrite)?;
        Ok(WorkflowsSaveResult {
            path: path.display().to_string(),
        })
    }

    async fn workflows_scripts_list(
        &self,
        params: WorkflowsScriptsListParams,
    ) -> anyhow::Result<WorkflowsScriptsListResult> {
        let workspace = match (params.workspace, params.thread_id) {
            (None, Some(thread_id)) => Some(self.runtime.workspace_for_thread(&thread_id).await?),
            (workspace, _) => workspace,
        };
        let mut listing = self.runtime.list_workflow_scripts(workspace).await?;
        for script in &mut listing.scripts {
            script.body = None;
        }
        Ok(WorkflowsScriptsListResult {
            scripts: listing.scripts,
            skipped: listing
                .skipped
                .into_iter()
                .map(|skipped| WorkflowsSkippedScript {
                    path: skipped.path.display().to_string(),
                    reason: skipped.reason,
                })
                .collect(),
        })
    }

    async fn workflows_scripts_read(
        &self,
        params: WorkflowsScriptsReadParams,
    ) -> anyhow::Result<WorkflowsScriptsReadResult> {
        let library = self.runtime.workflow_library(params.workspace).await?;
        Ok(WorkflowsScriptsReadResult {
            script: library.find(&params.name)?,
        })
    }

    async fn workflows_scripts_delete(
        &self,
        params: WorkflowsScriptsDeleteParams,
    ) -> anyhow::Result<WorkflowsScriptsDeleteResult> {
        let library = self.runtime.workflow_library(params.workspace).await?;
        let path = library
            .find(&params.name)?
            .source
            .path
            .context("a built-in workflow cannot be deleted")?;
        std::fs::remove_file(&path)?;
        Ok(WorkflowsScriptsDeleteResult { path })
    }
}
