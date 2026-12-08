use std::path::{Path, PathBuf};
use std::sync::Arc;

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
    let mut configs = Vec::new();
    for path in paths {
        let Ok(raw) = std::fs::read_to_string(&path) else {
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
                if let Ok(parsed) = roder_ext_mcp::parse_mcp_servers_json(&single) {
                    configs.extend(parsed);
                }
            }
        }
    }
    if configs.is_empty() {
        return None;
    }
    let ext = roder_ext_mcp::McpToolsExtension::discover_async(configs)
        .await
        .ok()?;
    (ext.tool_count() > 0).then(|| Arc::new(ext) as Arc<dyn roder_api::extension::RoderExtension>)
}
