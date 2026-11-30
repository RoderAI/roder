use serde::{Deserialize, Serialize};

use crate::extension::InferenceRouterId;
use crate::inference::{
    InferenceCapabilities, InferenceProviderMetadata, ModelDescriptor, ModelSelection,
    ReasoningConfig, RuntimeProfile, SpeedPolicyPhase,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ModelSelectionMode {
    Manual {
        provider: String,
        model: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reasoning: Option<String>,
    },
    Auto {
        option_id: String,
        router_id: InferenceRouterId,
        label: String,
        baseline: ModelSelection,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reasoning: Option<String>,
    },
}

impl ModelSelectionMode {
    pub fn manual(
        provider: impl Into<String>,
        model: impl Into<String>,
        reasoning: Option<String>,
    ) -> Self {
        Self::Manual {
            provider: provider.into(),
            model: model.into(),
            reasoning,
        }
    }

    pub fn auto(
        option_id: impl Into<String>,
        router_id: impl Into<String>,
        label: impl Into<String>,
        baseline: ModelSelection,
        profile: Option<String>,
        reasoning: Option<String>,
    ) -> Self {
        Self::Auto {
            option_id: option_id.into(),
            router_id: router_id.into(),
            label: label.into(),
            baseline,
            profile,
            reasoning,
        }
    }

    pub fn concrete_selection(&self) -> ModelSelection {
        match self {
            Self::Manual {
                provider, model, ..
            } => ModelSelection::roder(provider.clone(), model.clone()),
            Self::Auto { baseline, .. } => baseline.clone(),
        }
    }

    pub fn reasoning(&self) -> Option<&str> {
        match self {
            Self::Manual { reasoning, .. } | Self::Auto { reasoning, .. } => reasoning.as_deref(),
        }
    }

    pub fn is_auto(&self) -> bool {
        matches!(self, Self::Auto { .. })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InferenceRoutingOptionDescriptor {
    pub id: String,
    pub label: String,
    pub router_id: InferenceRouterId,
    pub baseline: ModelSelection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub objective: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    #[serde(default = "default_true")]
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<String>,
    #[serde(default)]
    pub metadata: serde_json::Value,
}

fn default_true() -> bool {
    true
}

impl InferenceRoutingOptionDescriptor {
    pub fn selectable(
        id: impl Into<String>,
        label: impl Into<String>,
        router_id: impl Into<String>,
        baseline: ModelSelection,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            router_id: router_id.into(),
            baseline,
            profile: None,
            objective: None,
            reasoning: None,
            available: true,
            unavailable_reason: None,
            metadata: serde_json::Value::Null,
        }
    }

    pub fn unavailable(mut self, reason: impl Into<String>) -> Self {
        self.available = false;
        self.unavailable_reason = Some(reason.into());
        self
    }

    pub fn selection_mode(&self) -> ModelSelectionMode {
        ModelSelectionMode::auto(
            self.id.clone(),
            self.router_id.clone(),
            self.label.clone(),
            self.baseline.clone(),
            self.profile.clone(),
            self.reasoning.clone(),
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InferenceRoutingContext {
    pub thread_id: String,
    pub turn_id: String,
    #[serde(default)]
    pub round_index: u32,
    #[serde(default)]
    pub runtime_profile: RuntimeProfile,
    pub default_selection: ModelSelection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_selection: Option<ModelSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<SpeedPolicyPhase>,
    #[serde(default)]
    pub transcript: InferenceRoutingTranscriptSummary,
    #[serde(default)]
    pub tools: InferenceRoutingToolSummary,
    #[serde(default)]
    pub candidates: Vec<InferenceRoutingCandidate>,
    #[serde(default)]
    pub signals: Vec<InferenceRoutingSignal>,
    #[serde(default)]
    pub prior_failures: u32,
    #[serde(default)]
    pub prior_escalations: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_input_tokens: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InferenceRoutingTranscriptSummary {
    #[serde(default)]
    pub item_count: u32,
    #[serde(default)]
    pub user_message_count: u32,
    #[serde(default)]
    pub assistant_message_count: u32,
    #[serde(default)]
    pub tool_result_count: u32,
    #[serde(default)]
    pub has_image_input: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_user_message_preview: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_tool_names: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approximate_tokens: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InferenceRoutingToolSummary {
    #[serde(default)]
    pub available_count: u32,
    #[serde(default)]
    pub has_file_tools: bool,
    #[serde(default)]
    pub has_shell_tools: bool,
    #[serde(default)]
    pub has_network_tools: bool,
    #[serde(default)]
    pub requires_tool_calls: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InferenceRoutingCandidate {
    pub selection: ModelSelection,
    pub provider: InferenceProviderMetadata,
    pub model: ModelDescriptor,
    pub capabilities: InferenceCapabilities,
    #[serde(default)]
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<String>,
}

impl InferenceRoutingCandidate {
    pub fn available(
        selection: ModelSelection,
        provider: InferenceProviderMetadata,
        model: ModelDescriptor,
        capabilities: InferenceCapabilities,
    ) -> Self {
        Self {
            selection,
            provider,
            model,
            capabilities,
            available: true,
            unavailable_reason: None,
        }
    }

    pub fn unavailable(
        selection: ModelSelection,
        provider: InferenceProviderMetadata,
        model: ModelDescriptor,
        capabilities: InferenceCapabilities,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            selection,
            provider,
            model,
            capabilities,
            available: false,
            unavailable_reason: Some(reason.into()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InferenceRoutingSignal {
    pub key: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
}

impl InferenceRoutingSignal {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            source: None,
            weight: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InferenceRoutingOutcome {
    Selected,
    Escalated,
    Fallback,
    #[default]
    Abstained,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InferenceRoutingDecision {
    pub router_id: InferenceRouterId,
    pub outcome: InferenceRoutingOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<ModelSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<ReasoningConfig>,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    #[serde(default)]
    pub matched_signals: Vec<InferenceRoutingSignal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<ModelSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_delta: Option<InferenceRoutingCostDelta>,
    #[serde(default)]
    pub metadata: serde_json::Value,
}

impl InferenceRoutingDecision {
    pub fn selected(
        router_id: impl Into<String>,
        selection: ModelSelection,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            router_id: router_id.into(),
            outcome: InferenceRoutingOutcome::Selected,
            selected: Some(selection),
            reasoning: None,
            reason: reason.into(),
            confidence: None,
            matched_signals: Vec::new(),
            baseline: None,
            cost_delta: None,
            metadata: serde_json::Value::Null,
        }
    }

    pub fn abstain(router_id: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            router_id: router_id.into(),
            outcome: InferenceRoutingOutcome::Abstained,
            selected: None,
            reasoning: None,
            reason: reason.into(),
            confidence: None,
            matched_signals: Vec::new(),
            baseline: None,
            cost_delta: None,
            metadata: serde_json::Value::Null,
        }
    }

    pub fn fallback(router_id: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            router_id: router_id.into(),
            outcome: InferenceRoutingOutcome::Fallback,
            selected: None,
            reasoning: None,
            reason: reason.into(),
            confidence: None,
            matched_signals: Vec::new(),
            baseline: None,
            cost_delta: None,
            metadata: serde_json::Value::Null,
        }
    }

    pub fn escalated(
        router_id: impl Into<String>,
        selection: ModelSelection,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            router_id: router_id.into(),
            outcome: InferenceRoutingOutcome::Escalated,
            selected: Some(selection),
            reasoning: None,
            reason: reason.into(),
            confidence: None,
            matched_signals: Vec::new(),
            baseline: None,
            cost_delta: None,
            metadata: serde_json::Value::Null,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InferenceRoutingCostDelta {
    pub selected_estimate: InferenceRoutingCostEstimate,
    pub baseline_estimate: InferenceRoutingCostEstimate,
    pub estimated_savings_usd: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classifier_overhead_usd: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InferenceRoutingCostEstimate {
    pub selection: ModelSelection,
    pub prompt_cost_usd: f64,
    pub completion_cost_usd: f64,
    pub total_cost_usd: f64,
    pub price_source: String,
    pub usage_source: String,
    #[serde(default)]
    pub incomplete: bool,
}

#[async_trait::async_trait]
pub trait InferenceRouter: Send + Sync + 'static {
    fn id(&self) -> InferenceRouterId;

    fn routing_options(&self) -> Vec<InferenceRoutingOptionDescriptor> {
        Vec::new()
    }

    async fn route(
        &self,
        context: InferenceRoutingContext,
    ) -> anyhow::Result<InferenceRoutingDecision>;
}

#[cfg(test)]
mod tests;
