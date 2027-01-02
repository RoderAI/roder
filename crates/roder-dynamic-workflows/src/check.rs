//! Running a workflow against sample answers, before it costs anything.

use std::time::Duration;

use roder_api::dynamic_workflows::{MAX_WORKFLOW_AGENTS, WorkflowScript};
use serde_json::Value;

use crate::agent::{AgentOutcome, AgentRequest};
use crate::engine::{self, Script};
use crate::journal::Journal;
use crate::schema;

const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowCheck {
    /// Agents the script started. A real run can differ, since it depends on
    /// real answers.
    pub agents: u32,
}

/// Runs the whole script, answering every agent call with a sample: text, or a
/// value built from the call's schema. The agent budget does not apply: a real
/// run that reaches it only pauses.
pub async fn check_workflow(
    script: &WorkflowScript,
    arguments: &Value,
) -> anyhow::Result<WorkflowCheck> {
    let (calls, mut asked) = tokio::sync::mpsc::unbounded_channel();
    let (answer, answers) = std::sync::mpsc::channel();
    let result = engine::spawn(Script {
        source: script.body.clone().unwrap_or_default(),
        arguments: arguments.clone(),
        journal: Journal::in_memory(),
        calls,
        answers,
    })?;
    let mut agents = 0;
    let run = async {
        while let Some(call) = asked.recv().await {
            agents += 1;
            anyhow::ensure!(
                agents <= MAX_WORKFLOW_AGENTS,
                "it started more than {MAX_WORKFLOW_AGENTS} agents with sample answers; bound its loops"
            );
            if let Some(schema) = &call.request.schema {
                schema::compile(schema)?;
            }
            let _ = answer.send((call.seq, sample_answer(&call.request)));
        }
        result
            .await
            .unwrap_or_else(|_| Err("the script crashed".to_string()))
            .map_err(anyhow::Error::msg)
    };
    tokio::time::timeout(TIMEOUT, run)
        .await
        .map_err(|_| anyhow::anyhow!("it did not finish with sample answers"))??;
    Ok(WorkflowCheck { agents })
}

fn sample_answer(request: &AgentRequest) -> AgentOutcome {
    let name = request.label.as_deref().unwrap_or("an agent");
    let mut outcome = AgentOutcome::completed(format!("Sample answer from {name}."));
    if let Some(schema) = &request.schema {
        let value = schema::sample(schema);
        outcome.text = value.to_string();
        outcome.structured = Some(value);
    }
    outcome
}
