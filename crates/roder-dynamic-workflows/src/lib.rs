//! Dynamic workflows: JavaScript modules that coordinate agents.
//!
//! A script calls `host.agent(prompt, options).wait()` and gets the agent's
//! real answer, so it can branch, loop, verify and merge like ordinary code.
//! It can do nothing else: no files, network, clock or other modules.

mod agent;
mod check;
mod engine;
mod host;
mod journal;
mod library;
mod manager;
mod phases;
mod run;
mod schema;
mod script;
mod store;

pub use agent::{AgentOutcome, AgentOutcomeStatus, AgentRequest};
pub use check::{WorkflowCheck, check_workflow};
pub use host::{AgentError, AgentReply, WorkflowAgent, WorkflowHost};
pub use library::{SkippedWorkflow, WorkflowLibrary, WorkflowListing, built_in_workflows};
pub use manager::{NewWorkflowRun, WorkflowManager};
pub use script::parse_workflow_script;

/// Turns what follows `/<workflow>` into the script's argument: nothing is
/// `null`, a JSON object is itself, and other text is `{query, objective}`.
pub fn workflow_arguments(text: &str) -> serde_json::Value {
    let text = text.trim();
    if text.is_empty() {
        return serde_json::Value::Null;
    }
    match serde_json::from_str(text) {
        Ok(serde_json::Value::Object(object)) => object.into(),
        _ => serde_json::json!({ "query": text, "objective": text }),
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}
