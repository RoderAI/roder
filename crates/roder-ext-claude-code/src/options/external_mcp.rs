use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use claude_code_sdk_rust::MCPServerConfig;
use roder_api::mcp_servers::is_roder_managed;
use serde_json::Value;

/// Discover external MCP servers from `$RODER_CONFIG_DIR/mcp.json` (when
/// `config_dir` is provided) and `<cwd>/.mcp.json` (when `cwd` is provided).
/// Workspace entries override config-dir entries of the same server name.
/// The reserved `"roder"` server name is skipped, and so are servers left to
/// Roder: see [`roder_api::mcp_servers`].
pub(super) fn discover_external_mcp_servers(
    config_dir: Option<&Path>,
    cwd: Option<&Path>,
) -> BTreeMap<String, MCPServerConfig> {
    let mut servers = BTreeMap::new();
    if let Some(dir) = config_dir {
        load_mcp_json_file(&dir.join("mcp.json"), &mut servers);
    }
    if let Some(workspace) = cwd {
        load_mcp_json_file(&workspace.join(".mcp.json"), &mut servers);
    }
    servers
}

fn load_mcp_json_file(path: &Path, out: &mut BTreeMap<String, MCPServerConfig>) {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return;
    };
    let Ok(parsed) = parse_external_mcp_json(&raw) else {
        return;
    };
    out.extend(
        parsed
            .into_iter()
            .filter(|(name, _)| !is_roder_managed(path, name)),
    );
}

pub(super) fn parse_external_mcp_json(
    raw: &str,
) -> anyhow::Result<BTreeMap<String, MCPServerConfig>> {
    let value: Value = serde_json::from_str(raw)?;
    let Some(map) = value
        .get("mcpServers")
        .or_else(|| value.get("servers"))
        .and_then(Value::as_object)
    else {
        return Ok(BTreeMap::new());
    };

    let mut out = BTreeMap::new();
    for (name, entry) in map {
        let name = name.trim();
        if name.is_empty()
            || name == "roder"
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            continue;
        }
        if let Some(cfg) = parse_server_entry(entry) {
            out.insert(name.to_string(), cfg);
        }
    }
    Ok(out)
}

fn parse_server_entry(entry: &Value) -> Option<MCPServerConfig> {
    let obj = entry.as_object()?;
    let transport = obj
        .get("type")
        .or_else(|| obj.get("transport"))
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase());

    if let Some(command) = obj
        .get("command")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let args: Vec<String> = obj
            .get("args")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let env = string_map(obj.get("env"));
        return Some(MCPServerConfig::Stdio {
            command: command.to_string(),
            args: (!args.is_empty()).then_some(args),
            env: (!env.is_empty()).then_some(env),
        });
    }

    let url = obj
        .get("url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let headers = string_map(obj.get("headers"));
    let headers = (!headers.is_empty()).then_some(headers);
    match transport.as_deref() {
        Some("http" | "streamable-http" | "streamable_http") => Some(MCPServerConfig::Http {
            url: url.to_string(),
            headers,
        }),
        _ => Some(MCPServerConfig::Sse {
            url: url.to_string(),
            headers,
        }),
    }
}

fn string_map(value: Option<&Value>) -> HashMap<String, String> {
    let Some(obj) = value.and_then(Value::as_object) else {
        return HashMap::new();
    };
    obj.iter()
        .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
        .collect()
}
