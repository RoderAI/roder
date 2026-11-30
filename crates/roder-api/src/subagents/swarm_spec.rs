use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::swarm::{
    AGENT_SWARM_MAX_SUBAGENTS, AGENT_SWARM_PROMPT_PLACEHOLDER, AgentSwarmChildKind,
    AgentSwarmChildOutcome, AgentSwarmChildSpec, AgentSwarmChildState, AgentSwarmConfig,
    AgentSwarmRequest,
};
use crate::inference::TokenUsage;

/// Outcome of a single resolved swarm child entry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentSwarmChildResult {
    pub index: usize,
    pub kind: AgentSwarmChildKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    pub outcome: AgentSwarmChildOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<AgentSwarmChildState>,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<TokenUsage>,
}

/// Aggregated, ordered swarm result returned to the lead model.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentSwarmResult {
    pub completed: usize,
    pub failed: usize,
    pub aborted: usize,
    pub children: Vec<AgentSwarmChildResult>,
}

impl AgentSwarmResult {
    pub fn from_children(children: Vec<AgentSwarmChildResult>) -> Self {
        let mut completed = 0;
        let mut failed = 0;
        let mut aborted = 0;
        for child in &children {
            match child.outcome {
                AgentSwarmChildOutcome::Completed => completed += 1,
                AgentSwarmChildOutcome::Failed => failed += 1,
                AgentSwarmChildOutcome::Aborted => aborted += 1,
            }
        }
        Self {
            completed,
            failed,
            aborted,
            children,
        }
    }

    /// `completed: 2, failed: 1` style summary; omits zero buckets.
    pub fn summary_line(&self) -> String {
        let mut parts = Vec::new();
        if self.completed > 0 {
            parts.push(format!("completed: {}", self.completed));
        }
        if self.failed > 0 {
            parts.push(format!("failed: {}", self.failed));
        }
        if self.aborted > 0 {
            parts.push(format!("aborted: {}", self.aborted));
        }
        if parts.is_empty() {
            "completed: 0".to_string()
        } else {
            parts.join(", ")
        }
    }

    /// A resume hint is useful when unfinished children carry agent ids.
    pub fn needs_resume_hint(&self) -> bool {
        self.children.iter().any(|child| {
            child.outcome != AgentSwarmChildOutcome::Completed && child.agent_id.is_some()
        })
    }

    /// Render the durable, transcript-safe `<agent_swarm_result>` text block.
    pub fn render_text(&self) -> String {
        let mut lines = vec![
            "<agent_swarm_result>".to_string(),
            format!("<summary>{}</summary>", self.summary_line()),
        ];
        if self.needs_resume_hint() {
            lines.push(
                "<resume_hint>Call agent_swarm with resume_agent_ids using the agent_id values in this result to continue unfinished work.</resume_hint>"
                    .to_string(),
            );
        }
        for child in &self.children {
            let mode = if child.kind == AgentSwarmChildKind::Resume {
                " mode=\"resume\"".to_string()
            } else {
                String::new()
            };
            let agent_id = child
                .agent_id
                .as_deref()
                .map(|id| format!(" agent_id=\"{}\"", escape_xml_attr(id)))
                .unwrap_or_default();
            let item = child
                .item
                .as_deref()
                .map(|item| format!(" item=\"{}\"", escape_xml_attr(item)))
                .unwrap_or_default();
            let state = child
                .state
                .map(|state| format!(" state=\"{}\"", state.as_str()))
                .unwrap_or_default();
            lines.push(format!(
                "<subagent{mode}{agent_id}{item}{state} outcome=\"{}\">{}</subagent>",
                child.outcome.as_str(),
                escape_xml_text(&child.body)
            ));
        }
        lines.push("</agent_swarm_result>".to_string());
        lines.join("\n")
    }
}

fn escape_xml_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_xml_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Validate an [`AgentSwarmRequest`] and build the ordered child specs.
///
/// Mirrors the documented contract: at least two `items` unless
/// `resume_agent_ids` is present; `prompt_template` is required whenever
/// `items` are present and must contain the `{{item}}` placeholder; filled
/// prompts must be distinct; resumed children are ordered before spawns; and
/// the total child count must not exceed `config.max_subagents`. No child is
/// dispatched if validation fails.
pub fn build_agent_swarm_specs(
    request: &AgentSwarmRequest,
    config: &AgentSwarmConfig,
) -> Result<Vec<AgentSwarmChildSpec>, AgentSwarmValidationError> {
    if request.description.trim().is_empty() {
        return Err(AgentSwarmValidationError::EmptyDescription);
    }

    let items: Vec<String> = request
        .items
        .iter()
        .map(|item| item.trim().to_string())
        .collect();
    if items.iter().any(|item| item.is_empty()) {
        return Err(AgentSwarmValidationError::EmptyItem);
    }

    let resume_entries: Vec<(String, String)> = request
        .resume_agent_ids
        .iter()
        .map(|(id, prompt)| (id.trim().to_string(), prompt.trim().to_string()))
        .collect();
    if resume_entries
        .iter()
        .any(|(id, prompt)| id.is_empty() || prompt.is_empty())
    {
        return Err(AgentSwarmValidationError::EmptyResumeEntry);
    }

    let item_count = items.len();
    let resume_count = resume_entries.len();
    let total = item_count + resume_count;

    if resume_count == 0 && item_count < 2 {
        return Err(AgentSwarmValidationError::TooFewItems);
    }
    let max = config.max_subagents.clamp(1, AGENT_SWARM_MAX_SUBAGENTS);
    if total > max {
        return Err(AgentSwarmValidationError::TooManySubagents { total, max });
    }

    let prompt_template = request
        .prompt_template
        .as_ref()
        .map(|template| template.trim().to_string())
        .filter(|template| !template.is_empty());

    if item_count > 0 {
        let Some(template) = prompt_template.as_ref() else {
            return Err(AgentSwarmValidationError::MissingPromptTemplate);
        };
        if !template.contains(AGENT_SWARM_PROMPT_PLACEHOLDER) {
            return Err(AgentSwarmValidationError::MissingPlaceholder);
        }
    }

    let mut specs = Vec::with_capacity(total);
    for (agent_id, prompt) in &resume_entries {
        specs.push(AgentSwarmChildSpec {
            index: specs.len() + 1,
            kind: AgentSwarmChildKind::Resume,
            item: None,
            prompt: prompt.clone(),
            resume_agent_id: Some(agent_id.clone()),
        });
    }

    if item_count > 0 {
        let template = prompt_template.expect("prompt template validated above");
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        for (offset, item) in items.iter().enumerate() {
            let prompt = template.replace(AGENT_SWARM_PROMPT_PLACEHOLDER, item);
            if let Some(previous) = seen.get(&prompt) {
                return Err(AgentSwarmValidationError::DuplicatePrompt {
                    first: *previous,
                    second: offset + 1,
                });
            }
            seen.insert(prompt.clone(), offset + 1);
            specs.push(AgentSwarmChildSpec {
                index: specs.len() + 1,
                kind: AgentSwarmChildKind::Spawn,
                item: Some(item.clone()),
                prompt,
                resume_agent_id: None,
            });
        }
    }

    Ok(specs)
}

/// Reasons an `agent_swarm` request is rejected before any child starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentSwarmValidationError {
    EmptyDescription,
    EmptyItem,
    EmptyResumeEntry,
    TooFewItems,
    TooManySubagents { total: usize, max: usize },
    MissingPromptTemplate,
    MissingPlaceholder,
    DuplicatePrompt { first: usize, second: usize },
}

impl std::fmt::Display for AgentSwarmValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyDescription => write!(f, "description must not be empty"),
            Self::EmptyItem => write!(f, "items must not contain empty values"),
            Self::EmptyResumeEntry => {
                write!(
                    f,
                    "resume_agent_ids entries must have non-empty ids and prompts"
                )
            }
            Self::TooFewItems => write!(
                f,
                "agent_swarm requires at least 2 items unless resume_agent_ids is provided"
            ),
            Self::TooManySubagents { total, max } => {
                write!(
                    f,
                    "agent_swarm supports at most {max} subagents (got {total})"
                )
            }
            Self::MissingPromptTemplate => {
                write!(f, "prompt_template is required when items are provided")
            }
            Self::MissingPlaceholder => write!(
                f,
                "prompt_template must include the {AGENT_SWARM_PROMPT_PLACEHOLDER} placeholder"
            ),
            Self::DuplicatePrompt { first, second } => write!(
                f,
                "duplicate subagent prompts from items {first} and {second}; agent_swarm requires distinct subagents"
            ),
        }
    }
}

impl std::error::Error for AgentSwarmValidationError {}
