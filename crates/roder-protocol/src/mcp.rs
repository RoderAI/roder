use roder_api::mcp_servers::McpServerInfo;
use serde::{Deserialize, Serialize};

/// The configured MCP servers after a request, returned by every
/// `mcp/servers/*` method except `login`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServersListResult {
    pub servers: Vec<McpServerInfo>,
    /// Config files that could not be read, and why.
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpServerParams {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpServerSetEnabledParams {
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpServerAddParams {
    pub name: String,
    /// The entry as it goes under `mcpServers` in the config file.
    pub config: serde_json::Value,
    /// Write to the workspace's `.mcp.json` instead of the user's `mcp.json`.
    #[serde(default)]
    pub project: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerLoginResult {
    /// The page where the user signs in. It returns to the machine the
    /// app-server runs on.
    pub auth_url: String,
}
