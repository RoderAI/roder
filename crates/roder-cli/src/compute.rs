//! Shared ComputeSDK Router connection for Flash and Roder's MCP registry.
use anyhow::{Result, ensure};
use roder_ext_mcp::{McpHttpClient, McpServerConfig};
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) fn config() -> Option<McpServerConfig> {
    let key = std::env::var("COMPUTE_API_KEY").ok().or_else(|| {
        std::fs::read_to_string(roder_config::config_dir().join("compute-api-key")).ok()
    })?;
    let key = key.trim();
    if key.is_empty() {
        return None;
    }
    Some(router(key))
}

fn router(key: &str) -> McpServerConfig {
    let mut server = McpServerConfig::new("computesdk", "https://platform.computesdk.com/mcp")
        .with_auth_token(key);
    server.enabled_tools = [
        "list_sandboxes",
        "get_sandbox",
        "create_sandbox",
        "destroy_sandbox",
        "get_quote",
        "sandboxes_get_options",
        "run_command",
        "read_file",
        "write_file",
        "make_directory",
        "remove_path",
        "sandbox_url",
        "list_processes",
        "start_process",
        "process_status",
        "wait_process",
        "write_process_stdin",
        "kill_process",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    server
}

#[derive(Clone, Deserialize)]
pub struct Sandbox {
    pub id: String,
    pub provider: String,
    pub label: Option<String>,
    pub status: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub sandboxes: Vec<Sandbox>,
    pub next_cursor: Option<String>,
}

#[derive(Clone)]
pub enum Action {
    List(Option<String>),
    Create,
    Destroy(String),
}

impl Action {
    fn request(self) -> (&'static str, Value) {
        match self {
            Self::List(None) => ("list_sandboxes", json!({})),
            Self::List(Some(cursor)) => ("list_sandboxes", json!({"cursor":cursor})),
            Self::Create => (
                "create_sandbox",
                json!({"size":"small","label":"Roder Flash"}),
            ),
            Self::Destroy(id) => ("destroy_sandbox", json!({"id":id})),
        }
    }

    pub async fn run(self) -> Result<Page> {
        let config = config().ok_or_else(|| anyhow::anyhow!("Set COMPUTE_API_KEY or save your key in ~/.roder/compute-api-key, then restart Flash."))?;
        let client = McpHttpClient::new(config)?;
        let result = self.execute(&client).await;
        let _ = client.shutdown().await;
        result
    }

    async fn execute(self, client: &McpHttpClient) -> Result<Page> {
        let listing = matches!(self, Self::List(_));
        let (tool, args) = self.request();
        let result = client.call_tool(tool, args).await?;
        ensure!(
            !result.is_error,
            "ComputeSDK declined {tool}. Check access and capacity, then refresh."
        );
        let page = if listing {
            result
        } else {
            let refreshed = client.call_tool("list_sandboxes", json!({})).await;
            let Ok(page) = refreshed else {
                anyhow::bail!("Change applied. Refresh to see the updated list.");
            };
            ensure!(
                !page.is_error,
                "Change applied. Refresh to see the updated list."
            );
            page
        };
        Ok(serde_json::from_value(page.data)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_sandbox_tools_are_enabled() {
        let cfg = router("test");
        assert!(cfg.tool_enabled("run_command"));
        assert!(!cfg.tool_enabled("providers_remove_key"));
        assert!(!cfg.tool_enabled("sandboxes_update_settings"));
    }

    #[test]
    fn list_and_destroy_target_the_selected_values() {
        let page: Page = serde_json::from_value(json!({"sandboxes":[{"id":"abc","provider":"host","label":null,"status":"running"}],"nextCursor":"more"})).unwrap();
        assert_eq!(
            Action::List(page.next_cursor).request(),
            ("list_sandboxes", json!({"cursor":"more"}))
        );
        assert_eq!(
            Action::Destroy(page.sandboxes[0].id.clone()).request(),
            ("destroy_sandbox", json!({"id":"abc"}))
        );
    }
}
