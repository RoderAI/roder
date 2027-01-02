//! The `workflow` tool: how the model writes, checks and runs workflows.

use std::sync::Arc;

use roder_api::dynamic_workflows::{WorkflowRun, WorkflowRunStatus};
use roder_api::events::{ThreadId, TurnId};
use roder_api::inference::ToolCallCompleted;
use roder_api::tools::{
    ToolCall, ToolExecutionContext, ToolExecutor, ToolRegistry, ToolResult, ToolSpec,
};
use roder_dynamic_workflows::workflow_arguments;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{StartWorkflowRequest, WorkflowSelection};
use crate::runtime::Runtime;

const NAME: &str = "workflow";
const GUIDE: &str = include_str!("guide.md");
const DESCRIPTION: &str = "Run a workflow: a short script that coordinates many agents and returns \
one report. Use it when the user asks for a workflow, or when work splits into many independent \
pieces that end in one result. For one or two helpers, use spawn_agent. Actions: `guide` explains \
how to write a script; read it before writing your first. `list` shows saved workflows and this \
conversation's runs. `check` tries a script for free: Roder \
makes up every agent's answer, so you supply none. `run` starts a saved workflow by `name`, or a \
`script` you wrote, which it checks first. A run continues in the background and \
its report arrives as a message when it ends, so finish your turn instead of polling.";

pub(crate) fn is_workflow_tool(name: &str) -> bool {
    name == NAME
}

/// Only `run` starts agents. The other actions read.
pub(crate) fn starts_workflow(call: &ToolCall) -> bool {
    is_workflow_tool(&call.name) && call.arguments["action"] == "run"
}

pub(crate) fn contribute_tools(registry: &mut ToolRegistry) -> anyhow::Result<()> {
    registry.register(Arc::new(WorkflowTool))
}

struct WorkflowTool;

#[async_trait::async_trait]
impl ToolExecutor for WorkflowTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: NAME.to_string(),
            description: DESCRIPTION.to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["guide", "list", "check", "run"] },
                    "name": { "type": "string", "description": "A saved workflow." },
                    "script": {
                        "type": "string",
                        "description": "The full text of a workflow file, instead of `name`."
                    },
                    "arguments": {
                        "type": "string",
                        "description": "What the script receives: plain text, or a JSON object as text."
                    },
                    "agent_budget": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": roder_api::dynamic_workflows::MAX_WORKFLOW_AGENTS,
                        "description": "The most agents to start before pausing to ask the user."
                    },
                    "wait": {
                        "type": "boolean",
                        "description": "Wait for the report instead of running in the background."
                    }
                },
                "required": ["action"],
                "additionalProperties": false
            }),
        }
    }

    async fn execute(&self, _: ToolExecutionContext, _: ToolCall) -> anyhow::Result<ToolResult> {
        anyhow::bail!("the workflow tool requires the Roder runtime")
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Guide,
    List,
    Check,
    Run,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
    action: Action,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    script: Option<String>,
    #[serde(default)]
    arguments: Option<String>,
    #[serde(default)]
    agent_budget: Option<u32>,
    #[serde(default)]
    wait: Option<bool>,
}

impl Arguments {
    fn selection(&self) -> anyhow::Result<WorkflowSelection> {
        let given = |value: &Option<String>| value.clone().filter(|text| !text.trim().is_empty());
        match (given(&self.name), given(&self.script)) {
            (Some(name), None) => Ok(WorkflowSelection::Named(name)),
            (None, Some(script)) => Ok(WorkflowSelection::Source(script)),
            _ => anyhow::bail!("give either `name` or `script`"),
        }
    }
}

/// Stops a run nobody is waiting for any more, such as when its turn is
/// interrupted.
struct StopOnDrop(Option<(Arc<Runtime>, String)>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        if let Some((runtime, run_id)) = self.0.take()
            && let Ok(handle) = tokio::runtime::Handle::try_current()
        {
            handle.spawn(async move {
                let _ = runtime.workflows.stop(&run_id).await;
            });
        }
    }
}

impl Runtime {
    pub(crate) async fn execute_workflow_control_tool(
        self: &Arc<Self>,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        call: &ToolCallCompleted,
        arguments: Value,
    ) -> ToolResult {
        let (text, data, is_error) = match self.workflow_tool(thread_id, turn_id, arguments).await {
            Ok((text, data)) => (text, data, false),
            Err(error) => {
                let text = format!("{error:#}");
                let data = json!({ "error": { "kind": "workflow", "message": text } });
                (text, data, true)
            }
        };
        ToolResult {
            id: call.id.clone(),
            name: call.name.clone(),
            text,
            data,
            is_error,
        }
    }

    async fn workflow_tool(
        self: &Arc<Self>,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        arguments: Value,
    ) -> anyhow::Result<(String, Value)> {
        let args: Arguments = serde_json::from_value(arguments)?;
        let config = self.workflow_config().await?;
        let workspace = self.workflow_workspace(None, Some(thread_id)).await?;
        let input = workflow_arguments(args.arguments.as_deref().unwrap_or_default());
        match args.action {
            Action::Guide => Ok((GUIDE.to_string(), json!({}))),
            Action::List => {
                let listing = self.list_workflow_scripts(Some(workspace.clone())).await?;
                let workflows: Vec<_> = listing
                    .scripts
                    .iter()
                    .map(|script| {
                        json!({
                            "name": script.name,
                            "description": script.description,
                            "when_to_use": script.when_to_use,
                            "path": script.source.path,
                        })
                    })
                    .collect();
                let skipped: Vec<_> = listing
                    .skipped
                    .iter()
                    .map(|file| json!({ "path": file.path, "reason": file.reason }))
                    .collect();
                let runs: Vec<_> = self
                    .workflows
                    .list(&workspace)
                    .iter()
                    .filter(|run| run.thread_id.as_ref() == Some(thread_id))
                    .take(10)
                    .map(run_status)
                    .collect();
                let data = json!({ "workflows": workflows, "skipped": skipped, "runs": runs });
                Ok((serde_json::to_string_pretty(&data)?, data))
            }
            Action::Check => {
                let (script, check) = self
                    .check_workflow_script(Some(workspace), args.selection()?, &input)
                    .await?;
                let text = format!(
                    "`{}` ran to the end with sample answers, starting {} agents. A real run \
                     depends on real answers.",
                    script.name, check.agents
                );
                Ok((text, json!({ "agents": check.agents })))
            }
            Action::Run => {
                anyhow::ensure!(
                    !self.workflows.is_agent_thread(thread_id),
                    "an agent inside a workflow cannot start another workflow"
                );
                let request = StartWorkflowRequest {
                    thread_id: Some(thread_id.clone()),
                    turn_id: Some(turn_id.clone()),
                    workspace: Some(workspace),
                    script: args.selection()?,
                    arguments: input,
                    agent_budget: args.agent_budget,
                };
                // The tool call itself was approved.
                let run = self.new_workflow_run(request).await?;
                let wait = args.wait.unwrap_or(false) || !config.background;
                let run = self.workflows.start(self.workflow_host(), run, !wait)?;
                if !wait {
                    let text = format!(
                        "Started workflow `{}` ({}). Its report will arrive as a message when it \
                         ends.",
                        run.script.name, run.run_id
                    );
                    return Ok((text, run_status(&run)));
                }
                let mut guard = StopOnDrop(Some((self.clone(), run.run_id.clone())));
                let run = self.workflows.wait_or_pause(&run.run_id).await?;
                guard.0 = None;
                match run.status {
                    WorkflowRunStatus::Completed => {
                        Ok((run.report.clone().unwrap_or_default(), run_status(&run)))
                    }
                    WorkflowRunStatus::Stopped => anyhow::bail!("the workflow was stopped"),
                    WorkflowRunStatus::Paused => {
                        let text = format!(
                            "The workflow paused: {}\nOnly the user can continue it, with \
                             `/workflows resume {id} <agent budget>` here or, once this session \
                             has ended, `roder workflows resume {id} --agent-budget N` in a shell. Tell them, and do not start \
                             it again.",
                            run.pause_reason.as_deref().unwrap_or("no reason given"),
                            id = run.run_id,
                        );
                        Ok((text, run_status(&run)))
                    }
                    _ => anyhow::bail!(
                        "the workflow failed: {}",
                        run.error.as_deref().unwrap_or("unknown error")
                    ),
                }
            }
        }
    }
}

fn run_status(run: &WorkflowRun) -> Value {
    let summary = run.summary();
    json!({
        "run_id": run.run_id,
        "workflow": run.script.name,
        "status": run.status,
        "pause_reason": run.pause_reason,
        "error": run.error,
        "agents": {
            "started": summary.agent_count,
            "completed": summary.completed_agent_count,
            "failed": summary.failed_agent_count,
        },
    })
}
