use crossterm::event::KeyEvent;
use roder_api::dynamic_workflows::WorkflowApprovalDecision;
use roder_protocol::{
    JsonRpcRequest, WorkflowsApproveParams, WorkflowsApproveResult, WorkflowsGetParams,
    WorkflowsGetResult, WorkflowsListParams, WorkflowsListResult, WorkflowsPauseParams,
    WorkflowsPauseResult, WorkflowsResumeParams, WorkflowsResumeResult, WorkflowsSaveParams,
    WorkflowsSaveResult, WorkflowsSaveScope, WorkflowsScriptsListParams,
    WorkflowsScriptsListResult, WorkflowsStartParams, WorkflowsStartResult, WorkflowsStopParams,
    WorkflowsStopResult,
};

use super::composer::composer_textarea;
use super::input_queue::PendingPrompt;
use super::{AppClient, TuiApp, decode_response, short_id};

mod detail;
mod native;
mod progress;
mod render;
mod state;

#[cfg(test)]
mod tests;

use state::WorkflowUiAction;
pub(super) use state::WorkflowUiState;

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(super) async fn run_workflow_slash_command(&mut self, args: &str) {
        let task = args.trim();
        let (name, arguments) = task.split_once(char::is_whitespace).unwrap_or((task, ""));
        if task.is_empty() {
            self.timeline
                .push_system("Usage: /workflow <name> [arguments], or /workflow <task>");
        } else {
            match self.is_workflow(name).await {
                Ok(true) => self.start_workflow(name, arguments.trim()).await,
                Ok(false) => self.submit_workflow_task(task).await,
                Err(err) => self.record_error(format!("could not list workflows: {err}")),
            }
        }
        self.push_event("slash command: /workflow".to_string());
    }

    pub(super) async fn run_workflows_slash_command(&mut self, args: &str) {
        let parts = args.split_whitespace().collect::<Vec<_>>();
        match parts.as_slice() {
            [] | ["list"] => self.show_workflows().await,
            ["scripts"] | ["scripts", "list"] => self.show_workflow_scripts().await,
            ["get", run_id] | [run_id] => self.show_workflow_detail(run_id).await,
            ["pause", run_id] => self.pause_workflow(run_id).await,
            ["resume", run_id] => self.resume_workflow(run_id, None).await,
            ["resume", run_id, budget] => match budget.parse() {
                Ok(budget) => self.resume_workflow(run_id, Some(budget)).await,
                Err(_) => self.record_error("the agent budget must be a number".to_string()),
            },
            ["stop", run_id] => self.stop_workflow(run_id).await,
            ["save", run_id] => self.save_workflow(run_id).await,
            _ => {
                self.timeline.push_system(
                    "Usage: /workflows [list|<run-id>|get <run-id>|pause <run-id>|resume <run-id> [agent budget]|stop <run-id>|save <run-id>|scripts]",
                );
                self.push_event("slash command: /workflows".to_string());
            }
        }
    }

    pub(super) async fn handle_workflow_key(&mut self, key: KeyEvent) -> bool {
        let Some(action) = self.workflows.key_action(key) else {
            return false;
        };
        match action {
            WorkflowUiAction::Approve(decision) => self.approve_pending_workflow(decision).await,
            WorkflowUiAction::Deny => {
                self.approve_pending_workflow(WorkflowApprovalDecision::Deny)
                    .await
            }
            WorkflowUiAction::EditPrompt => self.edit_pending_workflow_prompt(),
            WorkflowUiAction::ToggleScript => {}
            WorkflowUiAction::Close => self.workflows.close_panel(),
            WorkflowUiAction::Back => self.workflows.back_panel(),
            WorkflowUiAction::RefreshList => self.show_workflows().await,
            WorkflowUiAction::OpenSelected => {
                if let Some(run_id) = self.workflows.selected_run_id() {
                    self.show_workflow_detail(&run_id).await;
                }
            }
            WorkflowUiAction::MoveSelection(delta) => self.workflows.move_selection(delta),
            WorkflowUiAction::PauseSelected => {
                if let Some(run_id) = self.workflows.selected_run_id() {
                    self.pause_workflow(&run_id).await;
                }
            }
            WorkflowUiAction::ResumeSelected => {
                if let Some(run_id) = self.workflows.selected_run_id() {
                    self.resume_workflow(&run_id, None).await;
                }
            }
            WorkflowUiAction::StopSelected => {
                if let Some(run_id) = self.workflows.selected_run_id() {
                    self.stop_workflow(&run_id).await;
                }
            }
            WorkflowUiAction::SaveSelected => {
                if let Some(run_id) = self.workflows.selected_run_id() {
                    self.save_workflow(&run_id).await;
                }
            }
        }
        true
    }

    pub(super) async fn start_workflow(&mut self, name: &str, arguments: &str) {
        let result = self
            .workflow_request::<WorkflowsStartResult, _>(
                "workflows/start",
                WorkflowsStartParams {
                    name: Some(name.to_string()),
                    arguments: arguments.into(),
                    thread_id: Some(self.focused_thread_id().to_string()),
                    ..Default::default()
                },
            )
            .await;
        match result {
            Ok(result) if result.approval_required => {
                let approval_id = format!("approval-{}", result.run.run_id);
                let command = format!("{name} {arguments}").trim_end().to_string();
                self.workflows
                    .start_approval(approval_id, result.run, command);
                self.push_event(format!("workflow needs approval: {name}"));
            }
            Ok(result) => {
                self.timeline.push_system(format!(
                    "Workflow started: {name}. Its report will arrive here."
                ));
                self.workflows.record_run(result.run);
                self.push_event(format!("workflow started: {name}"));
            }
            Err(err) => self.record_error(format!("workflow {name} did not start: {err}")),
        }
    }

    /// Has the model write a workflow for a task and run it.
    async fn submit_workflow_task(&mut self, task: &str) {
        let pending = PendingPrompt::with_images(
            format!("/workflow {task}"),
            format!(
                "Use the `workflow` tool for this task: write a workflow script that fits it \
                 and run it.\n\nTask:\n{task}"
            ),
            Vec::new(),
        );
        if self.active_turn_id.is_some() {
            self.steer_prepared_prompt(pending);
        } else {
            self.start_prepared_prompt(pending).await;
        }
    }

    /// Whether `name` is a saved workflow.
    async fn is_workflow(&self, name: &str) -> anyhow::Result<bool> {
        let listing = self.list_workflow_scripts().await?;
        Ok(listing.scripts.iter().any(|script| script.name == name))
    }

    async fn list_workflow_scripts(&self) -> anyhow::Result<WorkflowsScriptsListResult> {
        self.workflow_request(
            "workflows/scripts/list",
            WorkflowsScriptsListParams {
                workspace: None,
                thread_id: Some(self.focused_thread_id().to_string()),
            },
        )
        .await
    }

    async fn approve_pending_workflow(&mut self, decision: WorkflowApprovalDecision) {
        let Some(run_id) = self.workflows.approval_run_id() else {
            return;
        };
        let result = self
            .workflow_request::<WorkflowsApproveResult, _>(
                "workflows/approve",
                WorkflowsApproveParams {
                    run_id: run_id.clone(),
                    decision,
                    reason: None,
                },
            )
            .await;
        match result {
            Ok(result) => {
                self.workflows.clear_approval();
                self.workflows.record_run(result.run.clone());
                if decision == WorkflowApprovalDecision::Deny {
                    self.timeline
                        .push_system(format!("Workflow denied: {}", result.run.script.name));
                } else {
                    self.timeline.push_system(format!(
                        "Workflow started: {}. Its report will arrive here.",
                        result.run.script.name
                    ));
                }
                self.push_event(format!("workflow approval: {:?}", decision));
            }
            Err(err) => self.record_error(format!("workflows/approve failed: {err}")),
        }
    }

    fn edit_pending_workflow_prompt(&mut self) {
        if let Some(prompt) = self.workflows.approval_prompt() {
            self.workflows.clear_approval();
            self.composer = composer_textarea(self.theme);
            self.composer.insert_str(format!("/workflow {prompt}"));
            self.timeline.focus_composer();
            self.push_event("workflow prompt restored".to_string());
        }
    }

    async fn show_workflows(&mut self) {
        match self
            .workflow_request::<WorkflowsListResult, _>(
                "workflows/list",
                WorkflowsListParams {
                    include_ended: true,
                    ..Default::default()
                },
            )
            .await
        {
            Ok(result) => {
                self.workflows.set_list(result.runs);
                self.push_event("slash command: /workflows".to_string());
            }
            Err(err) => self.record_error(format!("workflows/list failed: {err}")),
        }
    }

    async fn show_workflow_detail(&mut self, run_id: &str) {
        match self
            .workflow_request::<WorkflowsGetResult, _>(
                "workflows/get",
                WorkflowsGetParams {
                    run_id: run_id.to_string(),
                    include_script_body: true,
                },
            )
            .await
        {
            Ok(result) => {
                self.workflows.show_detail(result.run);
                self.push_event(format!("workflow detail: {}", short_id(run_id)));
            }
            Err(err) => self.record_error(format!("workflows/get failed: {err}")),
        }
    }

    async fn pause_workflow(&mut self, run_id: &str) {
        match self
            .workflow_request::<WorkflowsPauseResult, _>(
                "workflows/pause",
                WorkflowsPauseParams {
                    run_id: run_id.to_string(),
                    reason: None,
                },
            )
            .await
        {
            Ok(result) => self.workflows.record_run(result.run),
            Err(err) => self.record_error(format!("workflows/pause failed: {err}")),
        }
    }

    async fn resume_workflow(&mut self, run_id: &str, agent_budget: Option<u32>) {
        match self
            .workflow_request::<WorkflowsResumeResult, _>(
                "workflows/resume",
                WorkflowsResumeParams {
                    run_id: run_id.to_string(),
                    agent_budget,
                },
            )
            .await
        {
            Ok(result) => self.workflows.record_run(result.run),
            Err(err) => self.record_error(format!("workflows/resume failed: {err}")),
        }
    }

    async fn stop_workflow(&mut self, run_id: &str) {
        match self
            .workflow_request::<WorkflowsStopResult, _>(
                "workflows/stop",
                WorkflowsStopParams {
                    run_id: run_id.to_string(),
                },
            )
            .await
        {
            Ok(result) => self.workflows.record_run(result.run),
            Err(err) => self.record_error(format!("workflows/stop failed: {err}")),
        }
    }

    async fn save_workflow(&mut self, run_id: &str) {
        match self
            .workflow_request::<WorkflowsSaveResult, _>(
                "workflows/save",
                WorkflowsSaveParams {
                    run_id: run_id.to_string(),
                    scope: WorkflowsSaveScope::Workspace,
                    overwrite: true,
                },
            )
            .await
        {
            Ok(result) => {
                self.timeline
                    .push_system(format!("Workflow saved: {}", result.path));
                self.push_event(format!("workflow saved: {}", short_id(run_id)));
            }
            Err(err) => self.record_error(format!("workflows/save failed: {err}")),
        }
    }

    async fn show_workflow_scripts(&mut self) {
        match self.list_workflow_scripts().await {
            Ok(result) => {
                let mut lines = vec!["Workflows:".to_string()];
                lines.extend(
                    result
                        .scripts
                        .iter()
                        .map(|script| format!("/{} - {}", script.name, script.description)),
                );
                lines.extend(
                    result
                        .skipped
                        .iter()
                        .map(|file| format!("Skipped {}: {}", file.path, file.reason)),
                );
                self.timeline.push_system(lines.join("\n"));
            }
            Err(err) => self.record_error(format!("workflows/scripts/list failed: {err}")),
        }
    }

    async fn workflow_request<T, P>(&self, method: &str, params: P) -> anyhow::Result<T>
    where
        T: serde::de::DeserializeOwned,
        P: serde::Serialize,
    {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!(method)),
                method: method.to_string(),
                params: Some(serde_json::to_value(params)?),
            })
            .await;
        decode_response(res)
    }
}
