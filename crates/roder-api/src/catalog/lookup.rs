use super::*;
use crate::inference::{
    ModelDescriptor, ModelHarnessProfile, ModelProfileReasoning, ReasoningEffortDescriptor,
};
use crate::model_ref::{BACKEND_RODER, ModelRef};

pub fn built_in_providers() -> &'static [ProviderCatalogEntry] {
    BUILT_IN_PROVIDERS
}

pub fn built_in_models(include_hidden: bool) -> Vec<&'static ModelCatalogEntry> {
    BUILT_IN_MODELS
        .iter()
        .filter(|model| include_hidden || !model.hidden)
        .collect()
}

pub fn models_for_provider(provider: &str, include_hidden: bool) -> Vec<ModelDescriptor> {
    built_in_models(include_hidden)
        .into_iter()
        .filter(|model| model.provider == provider)
        .map(ModelDescriptor::from)
        .collect()
}

pub fn models_for_codex(include_hidden: bool) -> Vec<ModelDescriptor> {
    built_in_models(include_hidden)
        .into_iter()
        .filter(|model| model.provider == PROVIDER_OPENAI || model.provider == PROVIDER_CODEX)
        .map(ModelDescriptor::from)
        .collect()
}

/// Older Astra models that upstream discovery must not add back to the picker.
pub fn is_retired_astra_model(provider: &str, model: &str) -> bool {
    let id = match provider {
        PROVIDER_OPENAI | PROVIDER_CODEX => model,
        PROVIDER_OPENROUTER => {
            let Some(route) = model.strip_prefix("openai/") else {
                return false;
            };
            route.split_once(':').map_or(route, |(id, _)| id)
        }
        _ => return false,
    };
    matches!(
        id,
        "gpt-6-astra" | "gpt-6-astra-pro" | "gpt-6.2-astra" | "gpt-6.2-astra-pro"
    )
}

/// Strictly resolve a native `roder` catalog entry by canonical `(provider, model_id)`.
///
/// Unlike legacy id-only lookups, unknown or mismatched providers never fall
/// back to another provider's catalog entry. The only shared-roster exception is
/// `codex` OAuth, which exposes the OpenAI Responses model roster alongside
/// Codex-specific entries (matching [`models_for_codex`]).
pub fn lookup_provider_model(provider: &str, model_id: &str) -> Option<&'static ModelCatalogEntry> {
    let normalized = normalize_provider_id(provider);
    BUILT_IN_MODELS
        .iter()
        .find(|model| model.provider == normalized && model.id == model_id)
        .or_else(|| {
            (normalized == PROVIDER_CODEX).then(|| {
                BUILT_IN_MODELS
                    .iter()
                    .find(|model| model.provider == PROVIDER_OPENAI && model.id == model_id)
            })?
        })
}

/// Strictly resolve a catalog entry by canonical `<backend>/<provider>/<model_id>`.
///
/// Only native `roder` backend references resolve against Roder's built-in catalog.
pub fn lookup_model_ref(model_ref: &ModelRef) -> Option<&'static ModelCatalogEntry> {
    if model_ref.backend != BACKEND_RODER {
        return None;
    }
    lookup_provider_model(&model_ref.provider, &model_ref.model_id)
}

pub fn built_in_model_profile(model_ref: &ModelRef) -> Option<ModelHarnessProfile> {
    let entry = lookup_model_ref(model_ref)?;
    let mut profile = model_harness_profile_from_catalog(entry);
    profile.backend = model_ref.backend.clone();
    profile.provider = model_ref.provider.clone();
    Some(profile)
}

pub fn built_in_model_profiles() -> Vec<ModelHarnessProfile> {
    let mut profiles = Vec::new();
    for model in built_in_models(true) {
        profiles.push(model_harness_profile_from_catalog(model));
        if model.provider == PROVIDER_OPENAI
            && !BUILT_IN_MODELS
                .iter()
                .any(|entry| entry.provider == PROVIDER_CODEX && entry.id == model.id)
        {
            let mut codex_profile = model_harness_profile_from_catalog(model);
            codex_profile.provider = PROVIDER_CODEX.to_string();
            profiles.push(codex_profile);
        }
    }
    profiles
}

fn model_harness_profile_from_catalog(model: &ModelCatalogEntry) -> ModelHarnessProfile {
    ModelHarnessProfile {
        backend: BACKEND_RODER.to_string(),
        provider: model.provider.to_string(),
        model: model.id.to_string(),
        edit_tool: model.edit_tool.map(str::to_string),
        schema_policy: model.schema_policy,
        instruction_overlay: model.instruction_overlay,
        reasoning: ModelProfileReasoning {
            orientation: Some(model.default_reasoning.to_string()),
            execution: Some(default_execution_reasoning(model)),
            verification: Some(model.default_reasoning.to_string()),
            recovery: Some(model.default_reasoning.to_string()),
        },
        parallel_tool_calls: Some(model.parallel_tool_calls),
        auto_compact_token_limit: (model.auto_compact_token_limit > 0)
            .then_some(model.auto_compact_token_limit),
    }
}

fn default_execution_reasoning(model: &ModelCatalogEntry) -> String {
    if model
        .supported_reasoning
        .iter()
        .any(|option| option.effort == REASONING_LOW)
    {
        REASONING_LOW.to_string()
    } else {
        model.default_reasoning.to_string()
    }
}

pub fn model_supports_reasoning_effort(model_ref: &ModelRef, effort: &str) -> bool {
    lookup_model_ref(model_ref)
        .map(|entry| {
            entry
                .supported_reasoning
                .iter()
                .any(|option| option.effort == effort)
        })
        .unwrap_or(false)
}

pub fn normalize_provider_id(provider: &str) -> String {
    match provider.trim().to_ascii_lowercase().as_str() {
        "grok" | "x-ai" | "x.ai" => PROVIDER_XAI.to_string(),
        "grok-build" | "grok-oauth" | "xai-oauth" | "x-ai-oauth" | "xai-grok-oauth" => {
            PROVIDER_SUPERGROK.to_string()
        }
        "opencode" => PROVIDER_OPENCODE.to_string(),
        "go" | "opencode_go" | "opencode-go" => PROVIDER_OPENCODE_GO.to_string(),
        "openrouter" => PROVIDER_OPENROUTER.to_string(),
        "fireworks" | "fireworks-ai" | "fireworks_ai" => PROVIDER_FIREWORKS.to_string(),
        "roder-cloud" | "roder_cloud" | "rodercloud" | "roder.cloud" => {
            PROVIDER_RODER_CLOUD.to_string()
        }
        "composer" | "cursor-composer" => PROVIDER_CURSOR.to_string(),
        "claude_code" | "claudecode" => PROVIDER_CLAUDE_CODE.to_string(),
        "kimi" | "kimi-code" | "kimi_code" | "moonshot" => PROVIDER_KIMI_CODE.to_string(),
        "synthetic" | "synthetic-ai" | "synthetic_ai" | "synthetic.new" => {
            PROVIDER_SYNTHETIC.to_string()
        }
        "deepseek" | "deepseek-platform" | "deepseek_platform" => PROVIDER_DEEPSEEK.to_string(),
        "hopper" | "withhopper" | "withhopper.com" => PROVIDER_HOPPER.to_string(),
        "bedrock" | "aws-bedrock" | "aws_bedrock" | "amazon-bedrock" | "amazon_bedrock" => {
            PROVIDER_BEDROCK.to_string()
        }
        provider => provider.to_string(),
    }
}

impl From<&ModelCatalogEntry> for ModelDescriptor {
    fn from(model: &ModelCatalogEntry) -> Self {
        let supported_reasoning = model
            .supported_reasoning
            .iter()
            .map(|option| ReasoningEffortDescriptor {
                effort: option.effort.to_string(),
                description: option.description.to_string(),
            })
            .collect::<Vec<_>>();
        Self {
            id: model.id.to_string(),
            name: model.display_name.to_string(),
            context_window: (model.context_window > 0).then_some(model.context_window),
            default_reasoning: (!supported_reasoning.is_empty())
                .then(|| model.default_reasoning.to_string()),
            supported_reasoning,
        }
    }
}
