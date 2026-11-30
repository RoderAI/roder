use roder_api::command_shell::{default_command_shell, normalize_command_shell};
use roder_api::remote_runner::{RunnerDestination, RunnerManifest};
use roder_extension_host::SessionStoreConfig;

/// `[browser_use]` from config, turned on for this session by
/// `--browser-use`. When the flag asked for it, a missing `uvx` is reported
/// now rather than on the first browser call.
pub(crate) fn resolve_browser_use_config(
    cfg: Option<&roder_config::BrowserUseConfig>,
    flag: bool,
) -> Option<roder_config::BrowserUseConfig> {
    let mut browser_use = cfg.cloned().unwrap_or_default();
    browser_use.enabled |= flag;
    if !browser_use.enabled {
        return None;
    }
    if !cfg!(feature = "browser-use") {
        eprintln!("warning: browser-use is not built into this Roder distribution");
        return None;
    }
    #[cfg(feature = "browser-use")]
    if flag {
        let probe = roder_ext_browser_use::BrowserUseConfig {
            uvx: browser_use.uvx.clone(),
            ..Default::default()
        };
        if let Err(error) = roder_ext_browser_use::resolve_uvx(&probe) {
            eprintln!("warning: {error}");
        }
    }
    Some(browser_use)
}

pub(crate) fn resolve_tool_search_config(
    config: Option<&roder_config::ToolSearchConfig>,
) -> roder_api::inference::ToolSearchConfig {
    use roder_api::inference::ToolSearchConfig;

    let mut resolved = ToolSearchConfig::default();
    if let Some(config) = config {
        if let Some(mode) = config.mode.as_deref().and_then(parse_tool_search_mode) {
            resolved.mode = mode;
        }
        if let Some(max_catalog_items) = config.max_catalog_items {
            resolved.max_catalog_items = Some(max_catalog_items);
        }
        if let Some(include_mcp) = config.include_mcp {
            resolved.include_mcp = include_mcp;
        }
        if let Some(include_skills) = config.include_skills {
            resolved.include_skills = include_skills;
        }
        if let Some(fallback_to_explicit_tools) = config.fallback_to_explicit_tools {
            resolved.fallback_to_explicit_tools = fallback_to_explicit_tools;
        }
        if let Some(provider_variant) = config
            .provider_variant
            .as_deref()
            .and_then(parse_tool_search_provider_variant)
        {
            resolved.provider_variant = provider_variant;
        }
    }
    resolved
}

pub(crate) fn resolve_provider_tool_search_configs(
    providers: &std::collections::HashMap<String, roder_config::ProviderConfig>,
) -> std::collections::HashMap<String, roder_api::inference::ToolSearchConfigOverlay> {
    providers
        .iter()
        .filter_map(|(provider, config)| {
            config.tool_search.as_ref().map(|tool_search| {
                (
                    provider.clone(),
                    resolve_tool_search_config_overlay(Some(tool_search)),
                )
            })
        })
        .collect()
}

pub(crate) fn resolve_model_tool_search_configs(
    models: &std::collections::HashMap<roder_api::ModelRef, roder_config::ModelConfig>,
) -> std::collections::HashMap<roder_api::ModelRef, roder_api::inference::ToolSearchConfigOverlay> {
    models
        .iter()
        .filter_map(|(model, config)| {
            config.tool_search.as_ref().map(|tool_search| {
                (
                    model.clone(),
                    resolve_tool_search_config_overlay(Some(tool_search)),
                )
            })
        })
        .collect()
}

fn resolve_tool_search_config_overlay(
    config: Option<&roder_config::ToolSearchConfig>,
) -> roder_api::inference::ToolSearchConfigOverlay {
    let mut resolved = roder_api::inference::ToolSearchConfigOverlay::default();
    if let Some(config) = config {
        resolved.mode = config.mode.as_deref().and_then(parse_tool_search_mode);
        resolved.max_catalog_items = config.max_catalog_items;
        resolved.include_mcp = config.include_mcp;
        resolved.include_skills = config.include_skills;
        resolved.fallback_to_explicit_tools = config.fallback_to_explicit_tools;
        resolved.provider_variant = config
            .provider_variant
            .as_deref()
            .and_then(parse_tool_search_provider_variant);
    }
    resolved
}

fn parse_tool_search_mode(value: &str) -> Option<roder_api::inference::ToolSearchMode> {
    use roder_api::inference::ToolSearchMode;
    match value.trim().to_ascii_lowercase().as_str() {
        "explicit" | "disabled" | "off" => Some(ToolSearchMode::Explicit),
        "auto" => Some(ToolSearchMode::Auto),
        "provider_native" | "provider-native" | "native" => Some(ToolSearchMode::ProviderNative),
        _ => None,
    }
}

fn parse_tool_search_provider_variant(
    value: &str,
) -> Option<roder_api::inference::ToolSearchProviderVariant> {
    use roder_api::inference::ToolSearchProviderVariant;
    match value.trim().to_ascii_lowercase().as_str() {
        "default" | "auto" => Some(ToolSearchProviderVariant::Default),
        "regex" => Some(ToolSearchProviderVariant::Regex),
        "bm25" => Some(ToolSearchProviderVariant::Bm25),
        _ => None,
    }
}

pub(crate) fn resolve_tool_path_scope(
    config: Option<&roder_config::ToolsConfig>,
) -> anyhow::Result<roder_tools::ToolPathScope> {
    let Some(config) = config else {
        return Ok(roder_tools::ToolPathScope::default());
    };
    roder_tools::ToolPathScope::parse(&config.path_scope).ok_or_else(|| {
        anyhow::anyhow!(
            "invalid tools.path_scope {:?}; expected global or workspace",
            config.path_scope
        )
    })
}

pub(crate) fn resolve_command_shell(config: Option<&roder_config::ToolsConfig>) -> String {
    config
        .and_then(|tools| tools.shell.as_deref())
        .and_then(normalize_command_shell)
        .unwrap_or_else(default_command_shell)
}

pub(crate) fn resolve_tool_allowlist(config: Option<&roder_config::ToolsConfig>) -> Vec<String> {
    config
        .map(|tools| {
            tools
                .allowlist
                .iter()
                .map(|tool| tool.trim())
                .filter(|tool| !tool.is_empty())
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn resolve_session_store_config(
    config: Option<&roder_config::SessionsConfig>,
) -> anyhow::Result<SessionStoreConfig> {
    let Some(config) = config else {
        return Ok(SessionStoreConfig::Jsonl);
    };
    match config.store.trim().to_ascii_lowercase().as_str() {
        "" | "jsonl" | "jsonl-thread-store" => Ok(SessionStoreConfig::Jsonl),
        #[cfg(feature = "postgres-session")]
        "postgres" | "postgres-session" => {
            let postgres = config.postgres.as_ref().ok_or_else(|| {
                anyhow::anyhow!("[sessions.postgres] is required when sessions.store = 'postgres'")
            })?;
            let database_url = resolve_config_secret(
                postgres.database_url.as_deref(),
                postgres.database_url_env.as_deref(),
            )
            .ok_or_else(|| anyhow::anyhow!("PostgreSQL session database URL is required"))?;
            let tenant_id = resolve_config_secret(
                postgres.tenant_id.as_deref(),
                postgres.tenant_id_env.as_deref(),
            )
            .ok_or_else(|| anyhow::anyhow!("PostgreSQL session tenant id is required"))?;
            let mut resolved =
                roder_ext_postgres_session::PostgresSessionConfig::new(database_url, tenant_id)?;
            resolved.max_connections = postgres.max_connections;
            Ok(SessionStoreConfig::Postgres(resolved))
        }
        #[cfg(feature = "mysql-session")]
        "mysql" | "mysql-session" => {
            let mysql = config.mysql.as_ref().ok_or_else(|| {
                anyhow::anyhow!("[sessions.mysql] is required when sessions.store = 'mysql'")
            })?;
            let database_url = resolve_config_secret(
                mysql.database_url.as_deref(),
                mysql.database_url_env.as_deref(),
            )
            .ok_or_else(|| anyhow::anyhow!("MySQL session database URL is required"))?;
            let tenant_id =
                resolve_config_secret(mysql.tenant_id.as_deref(), mysql.tenant_id_env.as_deref())
                    .ok_or_else(|| anyhow::anyhow!("MySQL session tenant id is required"))?;
            let mut resolved =
                roder_ext_mysql_session::MysqlSessionConfig::new(database_url, tenant_id)?;
            resolved.max_connections = mysql.max_connections;
            Ok(SessionStoreConfig::Mysql(resolved))
        }
        #[cfg(not(feature = "postgres-session"))]
        "postgres" | "postgres-session" => {
            anyhow::bail!("the postgres session store is not built into this Roder distribution")
        }
        #[cfg(not(feature = "mysql-session"))]
        "mysql" | "mysql-session" => {
            anyhow::bail!("the mysql session store is not built into this Roder distribution")
        }
        other => {
            anyhow::bail!(
                "unsupported sessions.store {other:?}; expected 'jsonl', 'postgres', or 'mysql'"
            )
        }
    }
}

#[cfg(any(feature = "postgres-session", feature = "mysql-session"))]
fn resolve_config_secret(value: Option<&str>, env_name: Option<&str>) -> Option<String> {
    value
        .filter(|value| !value.trim().is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| {
            env_name
                .filter(|name| !name.trim().is_empty())
                .and_then(|name| std::env::var(name).ok())
                .filter(|value| !value.trim().is_empty())
        })
}

pub(crate) fn resolve_remote_runner_destination(
    config: Option<&roder_config::RemoteRunnersConfig>,
) -> anyhow::Result<Option<RunnerDestination>> {
    let Some(config) = config else {
        return Ok(None);
    };
    if !config.enabled {
        return Ok(None);
    }
    let destination_id = config
        .default_destination
        .as_deref()
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| anyhow::anyhow!("remote_runners.enabled requires default_destination"))?;

    if destination_id == "unix-local" && !config.destinations.contains_key(destination_id) {
        return Ok(Some(RunnerDestination {
            id: "unix-local".to_string(),
            provider_id: "unix-local".to_string(),
            config: serde_json::Value::Null,
            default_manifest: RunnerManifest::default(),
        }));
    }

    let destination = config.destinations.get(destination_id).ok_or_else(|| {
        anyhow::anyhow!(
            "unknown remote runner destination `{destination_id}`; define [remote_runners.destinations.{destination_id}]"
        )
    })?;
    validate_remote_runner_destination(destination_id, destination)?;
    Ok(Some(RunnerDestination {
        id: destination_id.to_string(),
        provider_id: destination.provider.clone(),
        config: destination.config.clone(),
        default_manifest: RunnerManifest::default(),
    }))
}

fn validate_remote_runner_destination(
    destination_id: &str,
    destination: &roder_config::RemoteRunnerDestinationConfig,
) -> anyhow::Result<()> {
    if destination.provider.trim().is_empty() {
        anyhow::bail!("remote runner destination `{destination_id}` requires provider");
    }
    for (name, env) in &destination.secret_env {
        if name.trim().is_empty() || env.trim().is_empty() {
            anyhow::bail!(
                "remote runner destination `{destination_id}` has an empty secret env reference"
            );
        }
    }
    reject_secret_like_runner_config(destination_id, &destination.config)
}

fn reject_secret_like_runner_config(
    destination_id: &str,
    value: &serde_json::Value,
) -> anyhow::Result<()> {
    match value {
        serde_json::Value::Object(object) => {
            for (key, value) in object {
                if secret_like_runner_key(key) {
                    anyhow::bail!(
                        "remote runner destination `{destination_id}` config key `{key}` looks secret-like; use secret_env instead"
                    );
                }
                reject_secret_like_runner_config(destination_id, value)?;
            }
        }
        serde_json::Value::Array(values) => {
            for value in values {
                reject_secret_like_runner_config(destination_id, value)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn secret_like_runner_key(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.contains("secret") || lower.contains("token") || lower.contains("api_key")
}
