use roder_api::events::{ThreadId, TurnId};
use roder_api::inference::{
    HostedWebSearchMode, InferenceCapabilities, ModelDescriptor, ModelSelection, ProviderAuthType,
};
use roder_api::inference_routing::{
    InferenceRoutingCostDelta, InferenceRoutingDecision, InferenceRoutingOptionDescriptor,
    InferenceRoutingOutcome, ModelSelectionMode,
};
use roder_api::model_ref::default_roder_backend;
use roder_api::policy_mode::PolicyMode;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use time::OffsetDateTime;

use crate::indexing::RetrievalDebugSummary;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelListResult {
    pub models: Vec<Model>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub id: String,
    pub name: String,
    #[serde(default = "default_roder_backend")]
    pub backend: String,
    pub model_provider: String,
    pub default_reasoning_effort: Option<String>,
    pub reasoning_efforts: Vec<String>,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WebSearchSettings {
    /// Hosted (OpenAI/Codex) web-search mode.
    pub mode: HostedWebSearchMode,
    /// When true, the external provider router is the active web-search source
    /// (`[web_search] mode = "external"`).
    #[serde(default)]
    pub external_enabled: bool,
    /// Active external provider id when `external_enabled` is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_provider: Option<String>,
    /// Status of each built-in external web-search provider.
    #[serde(default)]
    pub providers: Vec<WebSearchProviderStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WebSearchProviderStatus {
    /// Provider id, e.g. `tavily`.
    pub id: String,
    /// Provider sub-section is enabled in config.
    pub enabled: bool,
    /// An API key is resolvable (inline, env indirection, or canonical env).
    pub configured: bool,
    /// The key is saved in config, which wins over the environment.
    #[serde(default)]
    pub api_key_saved: bool,
    /// Environment variable the key can come from instead, e.g. `TAVILY_API_KEY`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,
    /// That variable is set for the app-server process.
    #[serde(default)]
    pub api_key_env_set: bool,
    /// This provider is the active external router selection.
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SearchIndexSettings {
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ShellSettings {
    pub shell: String,
    pub options: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderDescriptor {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub auth_type: ProviderAuthType,
    pub auth_label: Option<String>,
    pub authenticated: bool,
    pub auth_detail: Option<String>,
    pub recommended: bool,
    pub sort_order: i32,
    pub capabilities: InferenceCapabilities,
    pub models: Vec<ModelDescriptor>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProvidersListResult {
    #[serde(default = "default_roder_backend")]
    pub active_backend: String,
    pub active_provider: String,
    pub active_model: String,
    pub active_reasoning: String,
    #[serde(
        default,
        rename = "selectionMode",
        skip_serializing_if = "Option::is_none"
    )]
    pub selection_mode: Option<ModelSelectionMode>,
    #[serde(default, rename = "routingOptions")]
    pub routing_options: Vec<InferenceRoutingOptionDescriptor>,
    pub providers: Vec<ProviderDescriptor>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfigureParams {
    pub provider: String,
    pub api_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfigureResult {
    pub provider: String,
    pub authenticated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderClearParams {
    pub provider: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderClearResult {
    pub provider: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InferenceRoutingMetricsParams {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InferenceRoutingStatusParams {
    pub thread_id: ThreadId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InferenceRoutingDecisionEvent {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    #[serde(default)]
    pub round_index: u32,
    pub default_selection: ModelSelection,
    pub selected_selection: ModelSelection,
    pub decision: InferenceRoutingDecision,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

impl From<roder_api::events::InferenceRoutingDecisionEvent> for InferenceRoutingDecisionEvent {
    fn from(event: roder_api::events::InferenceRoutingDecisionEvent) -> Self {
        Self {
            thread_id: event.thread_id,
            turn_id: event.turn_id,
            round_index: event.round_index,
            default_selection: event.default_selection,
            selected_selection: event.selected_selection,
            decision: event.decision,
            timestamp: event.timestamp,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InferenceRoutingStatusResult {
    pub thread_id: ThreadId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    pub active: bool,
    pub decision_count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub router_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_outcome: Option<InferenceRoutingOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_selection: Option<ModelSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_selection: Option<ModelSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_decision: Option<InferenceRoutingDecisionEvent>,
    pub summary: RetrievalDebugSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InferenceRoutingCostSummary {
    pub selected_estimated_cost_usd: f64,
    pub baseline_estimated_cost_usd: f64,
    pub estimated_savings_usd: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classifier_overhead_usd: Option<f64>,
    pub incomplete_estimate_count: u64,
    pub priced_decision_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InferenceRoutingRegretSummary {
    pub retry_count: u64,
    pub failure_count: u64,
    pub turn_failed: bool,
    pub escalation_count: u64,
    pub fallback_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InferenceRoutingMetricsResult {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    pub decisions: Vec<InferenceRoutingDecisionEvent>,
    pub decision_count: u64,
    pub outcome_counts: BTreeMap<String, u64>,
    pub cost: InferenceRoutingCostSummary,
    pub regret: InferenceRoutingRegretSummary,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cost_deltas: Vec<InferenceRoutingCostDelta>,
    pub summary: RetrievalDebugSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderSelectParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    pub provider: String,
    pub model: Option<String>,
    pub reasoning: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSelectResult {
    #[serde(default = "default_roder_backend")]
    pub backend: String,
    pub provider: String,
    pub model: String,
    pub reasoning: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_switch_summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ModelSelectChoice {
    Manual {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        backend: Option<String>,
        provider: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reasoning: Option<String>,
    },
    Auto {
        option_id: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelectParams {
    pub selection: ModelSelectChoice,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelectResult {
    pub selection_mode: ModelSelectionMode,
    #[serde(default = "default_roder_backend")]
    pub backend: String,
    pub provider: String,
    pub model: String,
    pub reasoning: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_switch_summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsGetResult {
    #[serde(default)]
    pub model_context_window: Option<u32>,
    pub web_search: WebSearchSettings,
    pub search_index: SearchIndexSettings,
    pub shell: ShellSettings,
    #[serde(default = "default_roder_backend")]
    pub default_backend: String,
    pub default_provider: String,
    pub default_model: String,
    pub default_reasoning: String,
    pub default_mode: PolicyMode,
    #[serde(default)]
    pub agent_swarm_mode: bool,
    #[serde(default)]
    pub ultra_mode: bool,
    pub file_backed_dynamic_context: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsSetWebSearchParams {
    #[serde(default)]
    pub mode: HostedWebSearchMode,
    /// When set, activate this external provider router instead of changing the
    /// hosted mode. Persisted to config and applied to running threads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_provider: Option<String>,
    /// API key to save for `external_provider`, replacing any saved key. Never returned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_api_key: Option<String>,
    /// Remove the key saved for `external_provider` and read it from the
    /// provider's environment variable.
    #[serde(default)]
    pub external_api_key_from_env: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsSetWebSearchResult {
    pub web_search: WebSearchSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsSetSearchIndexParams {
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsSetSearchIndexResult {
    pub search_index: SearchIndexSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsSetShellParams {
    pub shell: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsSetShellResult {
    pub shell: ShellSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsSetDefaultModeParams {
    pub mode: PolicyMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsSetDefaultModeResult {
    pub default_mode: PolicyMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsSetFileBackedDynamicContextParams {
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsSetFileBackedDynamicContextResult {
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsSetModelContextWindowParams {
    pub model_context_window: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsSetModelContextWindowResult {
    pub model_context_window: Option<u32>,
    pub config_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderAuthResult {
    pub signed_in: bool,
    pub account_id: Option<String>,
}
