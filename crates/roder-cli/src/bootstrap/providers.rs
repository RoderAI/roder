use roder_api::catalog::{
    DEFAULT_MODEL_ID, PROVIDER_ANTHROPIC, PROVIDER_AUTO, PROVIDER_BEDROCK, PROVIDER_CLAUDE_CODE,
    PROVIDER_CODEX, PROVIDER_CURSOR, PROVIDER_DEEPSEEK, PROVIDER_FIREWORKS, PROVIDER_GEMINI,
    PROVIDER_HOPPER, PROVIDER_KIMI_CODE, PROVIDER_MOCK, PROVIDER_OPENAI, PROVIDER_OPENCODE,
    PROVIDER_OPENCODE_GO, PROVIDER_OPENROUTER, PROVIDER_RODER_CLOUD, PROVIDER_SUPERGROK,
    PROVIDER_SYNTHETIC, PROVIDER_VERTEX, PROVIDER_XAI, PROVIDER_XIAOMI_MIMO,
    PROVIDER_XIAOMI_MIMO_TOKEN_PLAN, normalize_provider_id,
};
use roder_extension_host::CustomInferenceProviderConfig;

use crate::bootstrap::provider_keys::ProviderKeys;
use crate::bootstrap::{env_nonempty, trim_nonempty};

pub(crate) fn custom_inference_providers(
    cfg: &roder_config::Config,
) -> Vec<CustomInferenceProviderConfig> {
    cfg.providers
        .iter()
        .filter_map(|(id, provider)| {
            let id = normalize_provider_id(id);
            if is_builtin_provider_id(&id) {
                return None;
            }
            let base_url = trim_nonempty(provider.base_url.clone())?;
            let api_key = trim_nonempty(provider.api_key.clone())
                .or_else(|| provider.api_key_env.as_deref().and_then(env_nonempty));
            Some(CustomInferenceProviderConfig {
                id: id.clone(),
                name: Some(id),
                api_key,
                base_url,
                protocol: provider.protocol,
                models: provider.models.clone(),
                context_window: provider.context_window,
                tool_allowlist: provider.tool_allowlist.clone(),
                capabilities: provider.capabilities,
            })
        })
        .collect()
}

fn is_builtin_provider_id(id: &str) -> bool {
    matches!(
        id,
        "auto"
            | "mock"
            | "openai"
            | "openai-speech"
            | "google-speech"
            | "codex"
            | "claude-code"
            | "anthropic"
            | "gemini"
            | "vertex"
            | "bedrock"
            | "xai"
            | "supergrok"
            | "opencode"
            | "opencode-go"
            | "openrouter"
            | "fireworks"
            | "roder-cloud"
            | "cursor"
            | "xiaomi-mimo"
            | "xiaomi-mimo-token-plan"
            | "synthetic"
            | "deepseek"
            | "hopper"
    )
}

pub(crate) fn resolve_provider_model(
    provider: Option<String>,
    model: Option<String>,
) -> (String, Option<String>) {
    if let Some(raw_model) = model.as_deref().map(str::trim).filter(|v| !v.is_empty())
        && let Ok(model_ref) = roder_api::ModelRef::parse(raw_model)
        && roder_api::is_built_in_backend(&model_ref.backend)
    {
        return (model_ref.provider, Some(model_ref.model_id));
    }
    let Some(provider) = provider else {
        return (PROVIDER_MOCK.to_string(), model);
    };
    if let Some((provider_id, model_id)) = provider.split_once('/') {
        let provider_id = provider_id.trim();
        let model_id = model_id.trim();
        if !provider_id.is_empty() && !model_id.is_empty() {
            return (
                normalize_provider_id(provider_id),
                model.or_else(|| Some(model_id.to_string())),
            );
        }
    }
    (normalize_provider_id(&provider), model)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProviderRepair {
    pub(crate) provider: String,
    pub(crate) model: String,
    pub(crate) persist: bool,
}

pub(crate) fn repair_unregistered_default_provider(
    provider: &str,
    keys: &ProviderKeys,
    custom_providers: &[CustomInferenceProviderConfig],
) -> Option<ProviderRepair> {
    if provider_can_be_registered(provider, keys, custom_providers) {
        return None;
    }
    Some(ProviderRepair {
        provider: PROVIDER_CODEX.to_string(),
        model: DEFAULT_MODEL_ID.to_string(),
        persist: should_persist_provider_repair(provider, custom_providers),
    })
}

/// Why a provider that `repair_unregistered_default_provider` replaces cannot
/// be used.
pub(crate) fn unavailable_provider_reason(provider: &str) -> String {
    if is_builtin_provider_id(provider) {
        format!("provider {provider:?} has no credentials; add its API key to use it")
    } else {
        format!("unknown provider {provider:?}")
    }
}

fn should_persist_provider_repair(
    provider: &str,
    custom_providers: &[CustomInferenceProviderConfig],
) -> bool {
    if env_nonempty("RODER_PROVIDER").is_some() || env_nonempty("RODER_MODEL").is_some() {
        return false;
    }
    !is_builtin_provider_id(provider)
        && !custom_providers.iter().any(|custom| custom.id == provider)
}

fn provider_can_be_registered(
    provider: &str,
    keys: &ProviderKeys,
    custom_providers: &[CustomInferenceProviderConfig],
) -> bool {
    match provider {
        PROVIDER_AUTO
        | PROVIDER_MOCK
        | PROVIDER_CODEX
        | PROVIDER_CLAUDE_CODE
        | PROVIDER_SUPERGROK
        | PROVIDER_OPENCODE
        | PROVIDER_OPENCODE_GO
        | PROVIDER_OPENROUTER
        | PROVIDER_FIREWORKS
        | PROVIDER_RODER_CLOUD
        | PROVIDER_XIAOMI_MIMO
        | PROVIDER_XIAOMI_MIMO_TOKEN_PLAN
        | PROVIDER_KIMI_CODE
        | PROVIDER_SYNTHETIC
        | PROVIDER_DEEPSEEK
        | PROVIDER_HOPPER => true,
        PROVIDER_CURSOR => keys.cursor.is_some() || keys.cursor_access_token.is_some(),
        PROVIDER_OPENAI => keys.openai.is_some(),
        PROVIDER_ANTHROPIC => keys.anthropic.is_some(),
        PROVIDER_GEMINI => keys.gemini.is_some(),
        PROVIDER_VERTEX => {
            keys.vertex_credentials_path.is_some() || keys.vertex_credentials_json.is_some()
        }
        PROVIDER_BEDROCK => {
            keys.bedrock_bearer_token.is_some()
                || (keys.bedrock_access_key_id.is_some()
                    && keys.bedrock_secret_access_key.is_some())
                || keys.bedrock_profile.is_some()
                || keys.bedrock_region.is_some()
                || keys.bedrock_base_url.is_some()
                || env_nonempty("AWS_WEB_IDENTITY_TOKEN_FILE").is_some()
                || env_nonempty("AWS_CONTAINER_CREDENTIALS_RELATIVE_URI").is_some()
                || env_nonempty("AWS_CONTAINER_CREDENTIALS_FULL_URI").is_some()
        }
        PROVIDER_XAI => keys.xai.is_some(),
        provider => custom_providers.iter().any(|custom| custom.id == provider),
    }
}

/// Select the best locally authenticated frontier `(provider, model)` pair as
/// the initial baseline for `auto` model mode without performing network I/O.
pub(crate) fn select_initial_auto_baseline(
    keys: &ProviderKeys,
    custom_providers: &[CustomInferenceProviderConfig],
) -> (String, String) {
    if claude_code_locally_authenticated(keys) {
        return (
            PROVIDER_CLAUDE_CODE.to_string(),
            "claude-fable-5-2".to_string(),
        );
    }
    if roder_codex_auth::Store::new().has_tokens() {
        return (PROVIDER_CODEX.to_string(), "gpt-6.3-astra".to_string());
    }
    if keys.anthropic.is_some() {
        return (
            PROVIDER_ANTHROPIC.to_string(),
            "claude-fable-5-2".to_string(),
        );
    }
    if keys.openai.is_some() {
        return (PROVIDER_OPENAI.to_string(), "gpt-6.3-astra".to_string());
    }
    if keys.gemini.is_some() {
        return (
            PROVIDER_GEMINI.to_string(),
            "gemini-3.1-pro-preview".to_string(),
        );
    }
    if keys.openrouter.is_some() {
        return (
            PROVIDER_OPENROUTER.to_string(),
            "anthropic/claude-fable-5.2".to_string(),
        );
    }
    if let Some(custom) = custom_providers
        .iter()
        .find(|provider| !provider.models.is_empty())
    {
        return (custom.id.clone(), custom.models[0].clone());
    }
    (PROVIDER_CODEX.to_string(), DEFAULT_MODEL_ID.to_string())
}

fn claude_code_locally_authenticated(keys: &ProviderKeys) -> bool {
    let has_cli = keys
        .claude_code_cli_path
        .as_deref()
        .is_some_and(|path| !path.trim().is_empty())
        || binary_on_path("claude");
    if !has_cli {
        return false;
    }
    if env_nonempty("ANTHROPIC_API_KEY").is_some()
        || env_nonempty("CLAUDE_CODE_OAUTH_TOKEN").is_some()
        || keys.anthropic.is_some()
    {
        return true;
    }
    if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR")
        && std::path::PathBuf::from(dir)
            .join(".credentials.json")
            .is_file()
    {
        return true;
    }
    if let Some(home) = std::env::var_os("HOME")
        && std::path::PathBuf::from(home)
            .join(".claude")
            .join(".credentials.json")
            .is_file()
    {
        return true;
    }
    cfg!(target_os = "macos")
}

fn binary_on_path(binary: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| dir.join(binary).is_file())
}
