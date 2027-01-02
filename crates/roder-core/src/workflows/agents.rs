//! Workflow agents are ordinary child threads, so they use the session's model,
//! permissions and approvals, and can be opened like any other conversation.

use std::sync::{Arc, Weak};

use anyhow::Context;
use roder_api::ModelRef;
use roder_api::dynamic_workflows::{WorkflowRun, WorkflowRunStatus};
use roder_api::events::{RoderEvent, ThreadId, TurnId};
use roder_api::inference::InstructionBundle;
use roder_api::inference_routing::ModelSelectionMode;
use roder_dynamic_workflows::{AgentError, AgentReply, AgentRequest, WorkflowAgent, WorkflowHost};

use crate::runtime::{CreateThreadRequest, Runtime, StartTurnRequest, ThreadRunnerSelection};
use crate::turn_answer::TurnEnd;

/// Everything a `readonly` agent may call. The allowlist is enforced when a
/// call is dispatched, not only when tools are advertised.
const READONLY_TOOLS: &[&str] = &[
    "read_file",
    "list_files",
    "grep",
    "glob",
    "view_image",
    "read_artifact",
    "grep_artifact",
    "tail_artifact",
    "web_search",
    "parallel_search",
    "parallel_extract",
];

const AGENT_INSTRUCTIONS: &str = "You are one agent in a workflow. A script sent you this task and \
will use your final message as its result, so put the complete answer there, not a note that you \
are done. No user is watching: do not ask questions, and if something is missing, say what. Do not \
start other agents or workflows.";

const READONLY_INSTRUCTIONS: &str =
    "Your tools can only read and search. Do not try to change files or run commands.";

/// Weak, because a run outlives neither the runtime nor its own host.
pub(super) struct RuntimeWorkflowHost(pub(super) Weak<Runtime>);

#[async_trait::async_trait]
impl WorkflowHost for RuntimeWorkflowHost {
    async fn start_agent(
        &self,
        run: &WorkflowRun,
        request: &AgentRequest,
    ) -> anyhow::Result<Box<dyn WorkflowAgent>> {
        let runtime = self.0.upgrade().context("Roder is shutting down")?;
        Ok(Box::new(runtime.start_workflow_agent(run, request).await?))
    }

    async fn emit(&self, event: RoderEvent) {
        if let Some(runtime) = self.0.upgrade() {
            runtime.emit(event).await;
        }
    }

    async fn finished(&self, run: &WorkflowRun) {
        // Whoever stopped a run already knows.
        if run.status == WorkflowRunStatus::Stopped {
            return;
        }
        if let (Some(runtime), Some(thread_id)) = (self.0.upgrade(), &run.thread_id)
            && let Err(error) = runtime.report_workflow(thread_id, run).await
        {
            warn_stderr!(
                "could not report workflow {} to its conversation: {error:#}",
                run.run_id
            );
        }
    }
}

struct ThreadAgent {
    runtime: Arc<Runtime>,
    thread_id: ThreadId,
    model: String,
    turn: StartTurnRequest,
    running: Option<TurnId>,
}

#[async_trait::async_trait]
impl WorkflowAgent for ThreadAgent {
    fn thread_id(&self) -> Option<ThreadId> {
        Some(self.thread_id.clone())
    }

    fn model(&self) -> Option<String> {
        Some(self.model.clone())
    }

    async fn ask(&mut self, message: &str) -> Result<AgentReply, AgentError> {
        // Subscribe first, so no event of the turn can be missed.
        let mut events = self.runtime.subscribe_events();
        let mut turn = self.turn.clone();
        turn.message = message.to_string();
        let turn_id = self.runtime.start_turn(turn).await;
        if turn_id.is_err() {
            self.runtime.outlast_shutdown().await;
        }
        let turn_id = turn_id.map_err(|error| AgentError::Failed(format!("{error:#}")))?;
        self.running = Some(turn_id.clone());
        let answer = self
            .runtime
            .turn_answer(&mut events, &self.thread_id, &turn_id)
            .await;
        self.running = None;
        if answer.is_err() {
            self.runtime.outlast_shutdown().await;
        }
        match answer {
            Ok(answer) => Ok(AgentReply {
                text: answer.text,
                usage: answer.usage,
            }),
            Err(TurnEnd::Interrupted) => Err(AgentError::Cancelled),
            Err(TurnEnd::Failed(error)) => Err(AgentError::Failed(error)),
        }
    }
}

impl Drop for ThreadAgent {
    fn drop(&mut self) {
        let Some(turn_id) = self.running.take() else {
            return;
        };
        let (runtime, thread_id) = (self.runtime.clone(), self.thread_id.clone());
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let _ = runtime.interrupt_turn(thread_id, turn_id).await;
            });
        }
    }
}

impl Runtime {
    /// Shutting down interrupts every turn. That is not an agent's answer, and
    /// reporting it as one would let the script carry on and save it. Waiting
    /// here leaves the run unfinished, so it can be resumed later.
    async fn outlast_shutdown(&self) {
        while !self.accepting_thread_events() {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }

    async fn start_workflow_agent(
        self: &Arc<Self>,
        run: &WorkflowRun,
        request: &AgentRequest,
    ) -> anyhow::Result<ThreadAgent> {
        let parent = match &run.thread_id {
            Some(thread_id) => self.load_thread_metadata(thread_id).await?,
            None => None,
        };
        let selection = self.workflow_agent_model(run, request).await?;
        let concrete = selection.concrete_selection();

        let mut instructions = AGENT_INSTRUCTIONS.to_string();
        if request.readonly {
            instructions = format!("{instructions} {READONLY_INSTRUCTIONS}");
        }
        if let Some(inherited) = parent
            .as_ref()
            .and_then(|parent| parent.developer_instructions.as_deref())
            .filter(|inherited| !inherited.trim().is_empty())
        {
            instructions = format!("{inherited}\n\n{instructions}");
        }
        let inherited_tools = parent
            .as_ref()
            .map(|parent| parent.tool_allowlist.clone())
            .unwrap_or_default();
        let name = request.label.as_deref().unwrap_or("agent");
        let mut thread = self
            .create_thread_with(CreateThreadRequest {
                title: Some(format!("{}: {name}", run.script.name)),
                workspace: run.workspace.clone(),
                workspace_id: parent
                    .as_ref()
                    .and_then(|parent| parent.workspace_id.clone()),
                root_id: parent.as_ref().and_then(|parent| parent.root_id.clone()),
                provider: Some(concrete.provider.clone()),
                model: Some(concrete.model.clone()),
                selection_mode: Some(selection.clone()),
                tool_allowlist: allowed_tools(inherited_tools, request.readonly),
                service_tier: parent
                    .as_ref()
                    .and_then(|parent| parent.service_tier.clone()),
                developer_instructions: Some(instructions),
                // A read-only agent must not reach tools the host executes.
                external_tools: parent
                    .as_ref()
                    .filter(|_| !request.readonly)
                    .map(|parent| parent.external_tools.clone())
                    .unwrap_or_default(),
                runner: parent
                    .as_ref()
                    .and_then(|parent| parent.runner_binding.as_ref())
                    .map(|binding| ThreadRunnerSelection {
                        provider_id: binding.destination.provider_id.clone(),
                        config: binding.destination.config.clone(),
                        workspace: binding.workspace.display().to_string(),
                        read_roots: binding
                            .read_roots
                            .iter()
                            .map(|path| path.display().to_string())
                            .collect(),
                    }),
            })
            .await?;
        if let Some(parent_id) = &run.thread_id {
            thread.parent_thread_id = Some(parent_id.clone());
            if let Some(store) = &self.thread_store {
                thread = store.update_thread_metadata(thread).await?;
            }
            // The session may be stricter or looser than the default.
            let mode = self.effective_policy_mode_for_thread(parent_id).await;
            if mode != self.status().await.policy_mode {
                self.set_thread_policy_mode(&thread.thread_id, mode).await?;
            }
        }
        Ok(ThreadAgent {
            runtime: self.clone(),
            model: concrete.model.clone(),
            turn: StartTurnRequest {
                thread_id: thread.thread_id.clone(),
                message: String::new(),
                images: Vec::new(),
                provider_override: Some(concrete.provider),
                model_override: Some(concrete.model),
                reasoning_override: selection.reasoning().map(str::to_string),
                workspace: thread.workspace,
                instructions: self.instructions_for_thread(run.thread_id.as_ref()).await,
                developer_context: None,
                task_ledger_required: false,
                service_tier_override: None,
            },
            thread_id: thread.thread_id,
            running: None,
        })
    }

    async fn instructions_for_thread(&self, thread_id: Option<&ThreadId>) -> InstructionBundle {
        let last = match thread_id {
            Some(thread_id) => self.thread_events.last_request(thread_id).await,
            None => None,
        };
        last.map_or_else(crate::default_instructions, |request| request.instructions)
    }

    /// The session's model, or the one the script names as `model` or
    /// `provider/model`.
    async fn workflow_agent_model(
        &self,
        run: &WorkflowRun,
        request: &AgentRequest,
    ) -> anyhow::Result<ModelSelectionMode> {
        let session = match &run.thread_id {
            Some(thread_id) => self.selection_mode_for_thread(thread_id).await?,
            None => None,
        };
        let session = match session {
            Some(selection) => selection,
            None => {
                let config = self.status().await;
                ModelSelectionMode::manual(
                    config.default_provider,
                    config.default_model,
                    config.reasoning,
                )
            }
        };
        let Some(name) = &request.model else {
            return Ok(session);
        };
        if let Some((provider, model)) = name.split_once('/')
            && self.engine_for(provider).is_ok()
        {
            return Ok(ModelSelectionMode::manual(provider, model, None));
        }
        if let Ok(model) = ModelRef::parse(name)
            && model.is_roder()
        {
            self.engine_for(&model.provider)?;
            return Ok(ModelSelectionMode::manual(
                model.provider,
                model.model_id,
                None,
            ));
        }
        let provider = session.concrete_selection().provider;
        Ok(ModelSelectionMode::manual(provider, name.as_str(), None))
    }
}

/// An empty allowlist means every tool.
fn allowed_tools(inherited: Vec<String>, readonly: bool) -> Vec<String> {
    if !readonly {
        return inherited;
    }
    let allowed: Vec<String> = READONLY_TOOLS
        .iter()
        .filter(|tool| inherited.is_empty() || inherited.iter().any(|name| name == *tool))
        .map(|tool| tool.to_string())
        .collect();
    if allowed.is_empty() {
        // Nothing overlaps. Keep the list non-empty, or it would allow
        // everything.
        return vec!["none".to_string()];
    }
    allowed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readonly_agents_never_gain_tools() {
        assert!(allowed_tools(Vec::new(), false).is_empty());
        let readonly = allowed_tools(Vec::new(), true);
        assert!(readonly.contains(&"grep".to_string()));
        assert!(!readonly.contains(&"shell".to_string()));
        let narrow = vec!["grep".to_string(), "shell".to_string()];
        assert_eq!(allowed_tools(narrow, true), ["grep"]);
        assert_eq!(allowed_tools(vec!["shell".into()], true), ["none"]);
    }
}
