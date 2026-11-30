use std::path::PathBuf;

use crate::{Config, dynamic_workflows};

/// Applies optional overrides from `O` onto `self` without overwriting fields
/// left unset in the overlay.
pub trait ConfigOverlay<O = Self> {
    fn apply_overlay(&mut self, overlay: &O);
}

/// Applies optional fields from `$overlay` onto `$target`, eliminating
/// repetitive `if overlay.field.is_some()` / `if let Some(v) = overlay.field`
/// blocks.
///
/// Field modes:
/// - `copy field`: copies `Some(v)` from `$overlay.field` into `$target.field`
/// - `opt field`: copies `Some(v)` from `$overlay.field` into `Option` `$target.field`
/// - `clone field`: clones `Some(v)` from `$overlay.field` into `$target.field`
/// - `opt_clone field`: clones `Some(v)` from `$overlay.field` into `Option` `$target.field`
#[macro_export]
macro_rules! overlay_fields {
    ($target:expr, $overlay:expr, { $($kind:ident $field:ident),* $(,)? }) => {
        $(
            $crate::overlay_fields!(@field $target, $overlay, $kind $field);
        )*
    };
    (@field $target:expr, $overlay:expr, copy $field:ident) => {
        if let Some(value) = $overlay.$field {
            $target.$field = value;
        }
    };
    (@field $target:expr, $overlay:expr, opt $field:ident) => {
        if $overlay.$field.is_some() {
            $target.$field = $overlay.$field;
        }
    };
    (@field $target:expr, $overlay:expr, clone $field:ident) => {
        if let Some(value) = $overlay.$field.as_ref() {
            $target.$field = value.clone();
        }
    };
    (@field $target:expr, $overlay:expr, opt_clone $field:ident) => {
        if $overlay.$field.is_some() {
            $target.$field = $overlay.$field.clone();
        }
    };
}

macro_rules! env_non_empty {
    ($env:expr, $key:expr => |$val:ident| $body:expr) => {
        if let Some($val) = $env($key)
            && !$val.trim().is_empty()
        {
            $body
        }
    };
}

macro_rules! env_parse {
    ($env:expr, $key:expr, $ty:ty => |$val:ident| $body:expr) => {
        if let Some(raw) = $env($key)
            && let Ok($val) = raw.trim().parse::<$ty>()
        {
            $body
        }
    };
}

macro_rules! env_bool {
    ($env:expr, $key:expr => |$val:ident| $body:expr) => {
        if let Some(raw) = $env($key)
            && let Some($val) = parse_bool(&raw)
        {
            $body
        }
    };
    ($env:expr, true $key:expr => $body:expr) => {
        if let Some(raw) = $env($key)
            && parse_bool(&raw).unwrap_or(false)
        {
            $body
        }
    };
}

pub(crate) fn apply_env_overrides(config: &mut Config) {
    apply_env_overrides_with(config, |key| std::env::var(key).ok());
}

pub(crate) fn apply_env_overrides_with(
    config: &mut Config,
    mut env: impl FnMut(&str) -> Option<String>,
) {
    env_non_empty!(env, "RODER_BACKEND" => |v| config.backend = Some(v));
    env_non_empty!(env, "RODER_PROVIDER" => |v| config.provider = Some(v));
    env_non_empty!(env, "RODER_MODEL" => |v| config.model = Some(v));
    env_non_empty!(env, "RODER_REASONING" => |v| config.reasoning = Some(v));
    env_non_empty!(env, "RODER_RUNTIME_PROFILE" => |v| config.runtime_profile = Some(v));
    env_parse!(env, "RODER_AUTO_COMPACT_TOKEN_LIMIT", u32 => |v| {
        config.auto_compact_token_limit = Some(v);
    });

    env_non_empty!(env, "RODER_SESSION_STORE" => |v| {
        config.sessions.get_or_insert_with(Default::default).store = v;
    });
    env_non_empty!(env, "RODER_POSTGRES_SESSION_URL" => |v| {
        config.sessions.get_or_insert_with(Default::default)
            .postgres.get_or_insert_with(Default::default).database_url = Some(v);
    });
    env_non_empty!(env, "RODER_POSTGRES_SESSION_TENANT" => |v| {
        config.sessions.get_or_insert_with(Default::default)
            .postgres.get_or_insert_with(Default::default).tenant_id = Some(v);
    });
    env_parse!(env, "RODER_POSTGRES_SESSION_MAX_CONNECTIONS", u32 => |v| {
        config.sessions.get_or_insert_with(Default::default)
            .postgres.get_or_insert_with(Default::default).max_connections = Some(v);
    });
    env_non_empty!(env, "RODER_MYSQL_SESSION_URL" => |v| {
        config.sessions.get_or_insert_with(Default::default)
            .mysql.get_or_insert_with(Default::default).database_url = Some(v);
    });
    env_non_empty!(env, "RODER_MYSQL_SESSION_TENANT" => |v| {
        config.sessions.get_or_insert_with(Default::default)
            .mysql.get_or_insert_with(Default::default).tenant_id = Some(v);
    });
    env_parse!(env, "RODER_MYSQL_SESSION_MAX_CONNECTIONS", u32 => |v| {
        config.sessions.get_or_insert_with(Default::default)
            .mysql.get_or_insert_with(Default::default).max_connections = Some(v);
    });

    env_bool!(env, true "RODER_DISABLE_CONTEXT_ARTIFACTS" => {
        config.context.get_or_insert_with(Default::default).file_backed_dynamic_context = false;
    });
    env_bool!(env, "RODER_FILE_BACKED_DYNAMIC_CONTEXT" => |v| {
        config.context.get_or_insert_with(Default::default).file_backed_dynamic_context = v;
    });

    if let Some(default_agent) =
        env("RODER_SUBAGENTS_DEFAULT").or_else(|| env("RODER_SUBAGENTS_DEFAULT_AGENT"))
        && !default_agent.trim().is_empty()
    {
        config
            .subagents
            .get_or_insert_with(Default::default)
            .default_agent = Some(default_agent);
    }
    env_parse!(env, "RODER_SUBAGENTS_MAX_DEPTH", usize => |v| {
        config.subagents.get_or_insert_with(Default::default).max_depth = Some(v);
    });
    env_bool!(env, true "RODER_LIVE_SUBAGENTS" => {
        config.subagents.get_or_insert_with(Default::default).live_test = true;
    });

    env_non_empty!(env, "RODER_POLICY_MODE" => |v| {
        config.policy_modes.get_or_insert_with(Default::default).default = Some(v);
    });
    env_bool!(env, "RODER_WARN_ON_BYPASS" => |v| {
        config.policy_modes.get_or_insert_with(Default::default).warn_on_bypass = Some(v);
    });

    env_non_empty!(env, "RODER_WEB_SEARCH_MODE" => |v| {
        config.web_search.get_or_insert_with(Default::default).mode = Some(v);
    });
    env_non_empty!(env, "RODER_TOOL_SEARCH_MODE" => |v| {
        config.tool_search.get_or_insert_with(Default::default).mode = Some(v);
    });

    dynamic_workflows::apply_env_overrides_with(
        config
            .dynamic_workflows
            .get_or_insert_with(Default::default),
        &mut env,
    );

    env_bool!(env, true "RODER_COMMANDS_DISABLED" => {
        config.commands.get_or_insert_with(Default::default).enabled = false;
    });
    env_bool!(env, "RODER_COMMANDS_ALLOW_SHELL" => |v| {
        config.commands.get_or_insert_with(Default::default).allow_shell_includes = v;
    });
    env_bool!(env, "RODER_COMMANDS_ALLOW_URL" => |v| {
        config.commands.get_or_insert_with(Default::default).allow_url_includes = v;
    });

    env_non_empty!(env, "RODER_TOOLS_PATH_SCOPE" => |v| {
        config.tools.get_or_insert_with(Default::default).path_scope = v;
    });
    env_non_empty!(env, "RODER_TOOLS_SHELL" => |v| {
        config.tools.get_or_insert_with(Default::default).shell = Some(v);
    });

    env_bool!(env, true "RODER_SEARCH_INDEX_DISABLED" => {
        config.search_index.get_or_insert_with(Default::default).enabled = false;
    });
    env_parse!(env, "RODER_SEARCH_INDEX_MAX_FILE_BYTES", u64 => |v| {
        config.search_index.get_or_insert_with(Default::default).max_file_bytes = Some(v);
    });

    env_bool!(env, true "RODER_NOTIFICATIONS_DISABLED" => {
        config.notifications.get_or_insert_with(Default::default).enabled = false;
    });
    env_bool!(env, "RODER_NOTIFY_TERMINAL" => |v| {
        config.notifications.get_or_insert_with(Default::default).terminal.enabled = v;
    });
    env_bool!(env, "RODER_NOTIFY_DESKTOP" => |v| {
        config.notifications.get_or_insert_with(Default::default).desktop.enabled = v;
    });
    if let Some(kinds) = env("RODER_NOTIFY_KINDS") {
        let kinds = kinds
            .split(',')
            .map(str::trim)
            .filter(|kind| !kind.is_empty())
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        if !kinds.is_empty() {
            config
                .notifications
                .get_or_insert_with(Default::default)
                .kinds = kinds;
        }
    }
    env_bool!(env, true "RODER_LIVE_NOTIFICATIONS" => {
        config.notifications.get_or_insert_with(Default::default).live_notifications = true;
    });

    env_bool!(env, "RODER_AUTOMATIONS_ENABLED" => |v| {
        config.app_server.get_or_insert_with(Default::default).automations.enabled = v;
    });
    env_non_empty!(env, "RODER_AUTOMATIONS_SERVER_ID" => |v| {
        config.app_server.get_or_insert_with(Default::default).automations.server_id = v;
    });
    env_non_empty!(env, "RODER_AUTOMATIONS_SERVER_ROLE" => |v| {
        config.app_server.get_or_insert_with(Default::default).automations.server_role = v;
    });
    env_non_empty!(env, "RODER_AUTOMATIONS_STORE" => |v| {
        config.app_server.get_or_insert_with(Default::default).automations.store_path =
            PathBuf::from(v);
    });

    env_non_empty!(env, "RODER_REMOTE_RUNNER" => |v| {
        let remote = config.remote_runners.get_or_insert_with(Default::default);
        remote.enabled = true;
        remote.default_destination = Some(v);
    });

    env_non_empty!(env, "RODER_MEMORIES_PATH" => |v| {
        config.memories.get_or_insert_with(Default::default).store_path = Some(PathBuf::from(v));
    });
    env_non_empty!(env, "RODER_MEMORY_BACKEND" => |v| {
        config.memories.get_or_insert_with(Default::default).backend = Some(v);
    });
    env_non_empty!(env, "RODER_MEMORY_EMBEDDING_PROVIDER" => |v| {
        config.memories.get_or_insert_with(Default::default).embedding_provider = Some(v);
    });
    env_non_empty!(env, "RODER_MEMORY_EMBEDDING_MODEL" => |v| {
        config.memories.get_or_insert_with(Default::default).embedding_model = Some(v);
    });
}

pub(crate) fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}
