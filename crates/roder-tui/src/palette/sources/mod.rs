mod commands;
mod features;
mod providers;
mod settings;
#[cfg(test)]
mod tests_features;
#[cfg(test)]
mod tests_providers;
mod workspace;

use roder_api::inference::HostedWebSearchMode;
use roder_api::policy_mode::PolicyMode;

pub(crate) const ASTRA_PERSISTENT: &str = "GPT-6.3 Astra Persistent";

pub(crate) fn astra_preset(provider: &str, model: &str, effort: Option<&str>) -> bool {
    matches!(
        provider,
        roder_api::PROVIDER_OPENAI | roder_api::PROVIDER_CODEX
    ) && model == "gpt-6.3-astra"
        && effort == Some(roder_api::REASONING_PERSISTENT)
}

pub use commands::{command_source, marketplace_source, workflow_import_source};
pub use features::{
    chrome_source, knowledge_source, media_source, memories_source, remote_source, roadmap_source,
};
pub use providers::{
    mode_source, model_source, provider_is_configured_for_picker, runner_source, theme_source,
};
pub use settings::settings_source;
pub(crate) use settings::web_search_key_status;
pub use workspace::{agent_source, file_source, thread_source};

fn short_id(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

fn policy_mode_label(mode: PolicyMode) -> &'static str {
    match mode {
        PolicyMode::Default => "default",
        PolicyMode::AcceptAll => "accept_all",
        PolicyMode::Bypass => "bypass",
    }
}

fn policy_mode_description(mode: PolicyMode) -> &'static str {
    match mode {
        PolicyMode::Default => "Ask before risky actions",
        PolicyMode::AcceptAll => "Accept all tool approvals without prompting",
        PolicyMode::Bypass => "Bypass policy gates",
    }
}

fn web_search_mode_id(mode: HostedWebSearchMode) -> &'static str {
    match mode {
        HostedWebSearchMode::Disabled => "disabled",
        HostedWebSearchMode::Cached => "cached",
        HostedWebSearchMode::Live => "live",
    }
}
