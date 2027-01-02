//! What a script asks of an agent, and what it gets back.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentRequest {
    pub prompt: String,
    /// `"Phase/name"` lists the agent under the phase with that title.
    pub label: Option<String>,
    #[serde(default)]
    pub readonly: bool,
    /// The JSON Schema the answer has to match.
    pub schema: Option<Value>,
    pub model: Option<String>,
}

impl AgentRequest {
    pub(crate) fn hash(&self) -> String {
        let bytes = serde_json::to_vec(self).unwrap_or_default();
        crate::hex(&Sha256::digest(bytes))
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AgentOutcomeStatus {
    Completed,
    Failed,
    Cancelled,
}

/// The value `.wait()` resolves to.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentOutcome {
    pub status: AgentOutcomeStatus,
    /// The agent's answer, or what went wrong.
    pub text: String,
    /// The parsed answer, when the request had a schema.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured: Option<Value>,
}

impl AgentOutcome {
    pub fn completed(text: impl Into<String>) -> Self {
        Self {
            status: AgentOutcomeStatus::Completed,
            text: text.into(),
            structured: None,
        }
    }

    pub fn failed(error: impl Into<String>) -> Self {
        Self {
            status: AgentOutcomeStatus::Failed,
            text: error.into(),
            structured: None,
        }
    }

    pub fn cancelled(reason: impl Into<String>) -> Self {
        Self {
            status: AgentOutcomeStatus::Cancelled,
            text: reason.into(),
            structured: None,
        }
    }
}
