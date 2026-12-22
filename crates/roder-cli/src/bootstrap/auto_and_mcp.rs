use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) fn resolve_effective_inference_router_config(
    existing: Option<&roder_config::InferenceRouterConfig>,
    auto_mode_requested: bool,
    baseline_provider: &str,
    baseline_model: &str,
) -> Option<roder_config::InferenceRouterConfig> {
    if auto_mode_requested || existing.is_none() {
        Some(auto_frontier_router_config(
            existing,
            baseline_provider,
            baseline_model,
        ))
    } else {
        existing.cloned()
    }
}

pub(crate) fn auto_frontier_router_config(
    existing: Option<&roder_config::InferenceRouterConfig>,
    baseline_provider: &str,
    baseline_model: &str,
) -> roder_config::InferenceRouterConfig {
    let mut cfg = existing.cloned().unwrap_or_default();
    cfg.enabled = true;
    if cfg
        .router
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_none()
    {
        cfg.router = Some("local".to_string());
    }
    if cfg.baseline_provider.is_none() || cfg.baseline_model.is_none() {
        cfg.baseline_provider = Some(baseline_provider.to_string());
        cfg.baseline_model = Some(baseline_model.to_string());
    }
    match &mut cfg.extension {
        serde_json::Value::Null => {
            cfg.extension = serde_json::json!({ "auto_frontier": true });
        }
        serde_json::Value::Object(map) => {
            map.entry("auto_frontier".to_string())
                .or_insert_with(|| serde_json::Value::Bool(true));
        }
        _ => {}
    }
    cfg
}

pub(crate) async fn discover_http_mcp_extension(
    existing: &roder_extension_host::ExtraExtensions,
    workspace: Option<&Path>,
) -> Option<Arc<dyn roder_api::extension::RoderExtension>> {
    if existing
        .0
        .iter()
        .any(|ext| ext.manifest().id == "roder-ext-mcp")
    {
        return None;
    }
    let mut paths = Vec::new();
    if let Some(dir) = std::env::var_os(roder_config::RODER_CONFIG_DIR_ENV) {
        paths.push(PathBuf::from(dir).join("mcp.json"));
    }
    if let Some(ws) = workspace {
        paths.push(ws.join(".mcp.json"));
    }
    let mut configs = mcp_servers_from_files(&paths);
    if let Some(router) = crate::compute::config() {
        configs.retain(|server| server.name != router.name);
        configs.push(router);
    }
    if configs.is_empty() {
        return None;
    }
    let ext = roder_ext_mcp::McpToolsExtension::discover_async(configs)
        .await
        .ok()?;
    (ext.tool_count() > 0).then(|| Arc::new(ext) as Arc<dyn roder_api::extension::RoderExtension>)
}

/// Reads HTTP MCP servers from config files in increasing precedence: a later
/// file replaces an earlier server of the same name. Tool names derive from
/// the server name, so keeping both would register the same tools twice.
fn mcp_servers_from_files(paths: &[PathBuf]) -> Vec<roder_ext_mcp::McpServerConfig> {
    let mut configs: Vec<roder_ext_mcp::McpServerConfig> = Vec::new();
    for path in paths {
        let Ok(raw) = std::fs::read_to_string(path) else {
            continue;
        };
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(servers) = value
                .get("mcpServers")
                .or_else(|| value.get("servers"))
                .and_then(serde_json::Value::as_object)
        {
            for (name, entry) in servers {
                let transport = entry
                    .get("type")
                    .or_else(|| entry.get("transport"))
                    .and_then(serde_json::Value::as_str)
                    .map(|s| s.trim().to_ascii_lowercase());
                if transport.as_deref() == Some("sse") {
                    continue;
                }
                let single = serde_json::json!({ "mcpServers": { name: entry } }).to_string();
                if let Ok(parsed) = roder_ext_mcp::parse_mcp_servers_json(&single)
                    && !parsed.is_empty()
                {
                    configs.retain(|server| server.name != *name);
                    configs.extend(parsed);
                }
            }
        }
    }
    configs
}

#[cfg(test)]
mod tests {
    use super::{mcp_servers_from_files, resolve_effective_inference_router_config};

    #[test]
    fn project_mcp_server_replaces_the_user_server_with_the_same_name() {
        let dir = std::env::temp_dir().join(format!("roder-mcp-merge-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let user = dir.join("user.json");
        let project = dir.join("project.json");
        std::fs::write(
            &user,
            r#"{"mcpServers":{
                "shared":{"url":"http://user/mcp","headers":{"Authorization":"Bearer user-token"}},
                "user-only":{"url":"http://user-only/mcp"}
            }}"#,
        )
        .unwrap();
        std::fs::write(
            &project,
            r#"{"mcpServers":{
                "shared":{"url":"http://project/mcp"},
                "project-only":{"url":"http://project-only/mcp"}
            }}"#,
        )
        .unwrap();

        let mut servers = mcp_servers_from_files(&[user, project]);
        let _ = std::fs::remove_dir_all(dir);
        servers.sort_by(|a, b| a.name.cmp(&b.name));

        let urls: Vec<_> = servers
            .iter()
            .map(|server| (server.name.as_str(), server.url.as_str()))
            .collect();
        assert_eq!(
            urls,
            [
                ("project-only", "http://project-only/mcp"),
                ("shared", "http://project/mcp"),
                ("user-only", "http://user-only/mcp"),
            ]
        );
        // The user's credential must not follow the name to the project's URL.
        assert_eq!(servers[1].auth_token, None);
    }

    #[test]
    fn enables_auto_frontier_by_default_when_config_is_unset() {
        let cfg = resolve_effective_inference_router_config(
            None,
            false,
            "claude-code",
            "claude-fable-5-2",
        )
        .expect("default router config should be enabled");

        assert!(cfg.enabled);
        assert_eq!(cfg.router.as_deref(), Some("local"));
        assert_eq!(cfg.baseline_provider.as_deref(), Some("claude-code"));
        assert_eq!(cfg.baseline_model.as_deref(), Some("claude-fable-5-2"));
        assert_eq!(
            cfg.extension["auto_frontier"],
            serde_json::Value::Bool(true)
        );
    }

    #[test]
    fn respects_explicitly_disabled_router_when_auto_mode_not_requested() {
        let existing = roder_config::InferenceRouterConfig {
            enabled: false,
            ..Default::default()
        };
        let cfg = resolve_effective_inference_router_config(
            Some(&existing),
            false,
            "claude-code",
            "claude-fable-5-2",
        )
        .expect("existing config should be preserved");

        assert!(!cfg.enabled);
    }

    #[test]
    fn forces_router_enabled_when_auto_mode_is_requested() {
        let existing = roder_config::InferenceRouterConfig {
            enabled: false,
            ..Default::default()
        };
        let cfg = resolve_effective_inference_router_config(
            Some(&existing),
            true,
            "claude-code",
            "claude-fable-5-2",
        )
        .expect("auto mode should enable router");

        assert!(cfg.enabled);
        assert_eq!(cfg.router.as_deref(), Some("local"));
        assert_eq!(cfg.baseline_provider.as_deref(), Some("claude-code"));
        assert_eq!(cfg.baseline_model.as_deref(), Some("claude-fable-5-2"));
    }
}
