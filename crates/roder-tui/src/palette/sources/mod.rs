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

pub use commands::{command_source, marketplace_source, workflow_import_source};
pub use features::{
    chrome_source, knowledge_source, media_source, memories_source, remote_source, roadmap_source,
};
pub use providers::{
    mode_source, model_source, provider_is_configured_for_picker, runner_source, theme_source,
};
pub use settings::settings_source;
pub use workspace::{agent_source, file_source, thread_source};

fn short_id(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

fn policy_mode_label(mode: PolicyMode) -> &'static str {
    match mode {
        PolicyMode::Default => "default",
        PolicyMode::AcceptAll => "accept_all",
        PolicyMode::Plan => "plan",
        PolicyMode::Bypass => "bypass",
    }
}

fn policy_mode_description(mode: PolicyMode) -> &'static str {
    match mode {
        PolicyMode::Default => "Ask before risky actions",
        PolicyMode::AcceptAll => "Accept all tool approvals without prompting",
        PolicyMode::Plan => "Plan-only mode",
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
