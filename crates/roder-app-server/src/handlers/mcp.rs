//! MCP servers of the running Roder: see `roder_ext_mcp::McpManager`.

use roder_ext_mcp::McpManager;
use roder_protocol::*;

use crate::router::RpcRouter;
use crate::server::{AppServer, internal_error, invalid_params};

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .no_params("mcp/servers/list", |s| {
            Box::pin(async { s.change_mcp_servers(|_| Ok(())) })
        })
        .no_params("mcp/servers/reload", |s| {
            Box::pin(async {
                s.change_mcp_servers(|manager| {
                    manager.reload();
                    Ok(())
                })
            })
        })
        .typed("mcp/servers/add", |s, p: McpServerAddParams| {
            Box::pin(async move { s.change_mcp_servers(|m| m.add(&p.name, p.config, p.project)) })
        })
        .typed("mcp/servers/remove", |s, p: McpServerParams| {
            Box::pin(async move { s.change_mcp_servers(|m| m.remove(&p.name)) })
        })
        .typed(
            "mcp/servers/setEnabled",
            |s, p: McpServerSetEnabledParams| {
                Box::pin(async move { s.change_mcp_servers(|m| m.set_enabled(&p.name, p.enabled)) })
            },
        )
        .typed("mcp/servers/reconnect", |s, p: McpServerParams| {
            Box::pin(async move { s.change_mcp_servers(|m| m.reconnect(&p.name)) })
        })
        .typed("mcp/servers/logout", |s, p: McpServerParams| {
            Box::pin(async move { s.change_mcp_servers(|m| m.logout(&p.name)) })
        })
        .typed("mcp/servers/login", |s, p: McpServerParams| {
            Box::pin(async move {
                let auth_url = s
                    .mcp_manager()?
                    .login(&p.name)
                    .await
                    .map_err(|error| invalid_params(format!("{error:#}")))?;
                serde_json::to_value(McpServerLoginResult { auth_url }).map_err(internal_error)
            })
        });
}

impl AppServer {
    fn mcp_manager(&self) -> Result<&McpManager, JsonRpcError> {
        self.runtime
            .registry()
            .tools
            .iter()
            .find_map(|contributor| contributor.manager()?.downcast_ref())
            .ok_or_else(|| invalid_params("this Roder does not manage MCP servers"))
    }

    fn change_mcp_servers(
        &self,
        change: impl FnOnce(&McpManager) -> anyhow::Result<()>,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let manager = self.mcp_manager()?;
        change(manager).map_err(|error| invalid_params(format!("{error:#}")))?;
        serde_json::to_value(McpServersListResult {
            servers: manager.servers(),
            problems: manager.problems(),
        })
        .map_err(internal_error)
    }
}
