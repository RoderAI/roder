use std::sync::Arc;

use roder_api::extension::ToolProviderId;
use roder_api::tools::{
    ToolCall, ToolContributor, ToolExecutionContext, ToolExecutor, ToolRegistry, ToolResult,
    ToolSpec,
};

use crate::client::{McpHttpClient, McpToolDescriptor, McpToolOutcome};
use crate::config::McpToolCallAuthMode;
use crate::manager::LocalServer;

pub const MCP_TOOL_PROVIDER_ID: &str = "mcp-tools";

/// Conventional Roder name for an MCP-sourced tool.
pub fn mcp_tool_name(server: &str, remote_tool: &str) -> String {
    format!("mcp__{server}__{remote_tool}")
}

/// Contributes every discovered remote tool to the agent's tool registry.
pub struct McpToolContributor {
    tools: Vec<Arc<McpRemoteTool>>,
}

impl McpToolContributor {
    pub fn new(tools: Vec<Arc<McpRemoteTool>>) -> Self {
        Self { tools }
    }
}

impl ToolContributor for McpToolContributor {
    fn id(&self) -> ToolProviderId {
        MCP_TOOL_PROVIDER_ID.to_string()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        for tool in &self.tools {
            registry.register(tool.clone())?;
        }
        Ok(())
    }
}

/// How Roder presents a server's tool to the model.
fn tool_spec(server: &str, descriptor: &McpToolDescriptor) -> ToolSpec {
    ToolSpec {
        name: mcp_tool_name(server, &descriptor.name),
        description: descriptor
            .description
            .clone()
            .unwrap_or_else(|| format!("MCP tool {}", descriptor.name)),
        parameters: descriptor
            .input_schema
            .clone()
            .unwrap_or_else(|| serde_json::json!({ "type": "object", "properties": {} })),
    }
}

fn call_arguments(call: &ToolCall) -> serde_json::Value {
    if call.arguments.is_object() {
        call.arguments.clone()
    } else {
        serde_json::json!({})
    }
}

fn tool_result(call: ToolCall, outcome: anyhow::Result<McpToolOutcome>) -> ToolResult {
    let (text, data, is_error) = match outcome {
        Ok(outcome) => {
            let data = match outcome.image_url {
                Some(url) => with_image(outcome.data, &url),
                None => outcome.data,
            };
            (outcome.text, data, outcome.is_error)
        }
        Err(error) => (
            format!("MCP tool call failed: {error:#}"),
            serde_json::Value::Null,
            true,
        ),
    };
    ToolResult {
        id: call.id,
        name: call.name,
        text,
        data,
        is_error,
    }
}

/// Adds an image where every provider looks for one.
fn with_image(data: serde_json::Value, url: &str) -> serde_json::Value {
    let mut data = match data {
        serde_json::Value::Object(data) => data,
        serde_json::Value::Null => serde_json::Map::new(),
        other => serde_json::Map::from_iter([("structuredContent".to_string(), other)]),
    };
    data.insert(
        roder_api::transcript::VIEW_IMAGE_DISPLAY_KEY.to_string(),
        serde_json::json!({ "image_url": url }),
    );
    serde_json::Value::Object(data)
}

/// One tool of a local server.
pub(crate) struct McpLocalTool {
    pub server: Arc<LocalServer>,
    pub descriptor: McpToolDescriptor,
}

#[async_trait::async_trait]
impl ToolExecutor for McpLocalTool {
    fn spec(&self) -> ToolSpec {
        tool_spec(self.server.name(), &self.descriptor)
    }

    fn execution_mode(&self) -> roder_api::tools::ToolExecutionMode {
        roder_api::tools::ToolExecutionMode::Exclusive
    }

    async fn execute(&self, _: ToolExecutionContext, call: ToolCall) -> anyhow::Result<ToolResult> {
        let outcome = self
            .server
            .call_tool(&self.descriptor.name, call_arguments(&call))
            .await;
        Ok(tool_result(call, outcome))
    }
}

/// One remote MCP tool proxied through `tools/call`.
pub struct McpRemoteTool {
    client: McpHttpClient,
    descriptor: McpToolDescriptor,
}

impl McpRemoteTool {
    pub fn new(client: McpHttpClient, descriptor: McpToolDescriptor) -> Self {
        Self { client, descriptor }
    }

    pub fn remote_name(&self) -> &str {
        &self.descriptor.name
    }
}

#[async_trait::async_trait]
impl ToolExecutor for McpRemoteTool {
    fn spec(&self) -> ToolSpec {
        tool_spec(&self.client.config().name, &self.descriptor)
    }

    fn execution_mode(&self) -> roder_api::tools::ToolExecutionMode {
        let trusted = self
            .client
            .config()
            .trusted_read_only_tools
            .iter()
            .any(|name| name == &self.descriptor.name);
        let read_only = self.descriptor.annotations.as_ref().is_some_and(|hints| {
            hints.read_only_hint == Some(true) && hints.destructive_hint != Some(true)
        });
        if trusted && read_only {
            roder_api::tools::ToolExecutionMode::SharedRead
        } else {
            roder_api::tools::ToolExecutionMode::Exclusive
        }
    }

    async fn execute(
        &self,
        ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        let client = match execution_client(&self.client, &ctx.thread_id) {
            Ok(client) => client,
            Err(error) => {
                return Ok(ToolResult {
                    id: call.id,
                    name: call.name,
                    text: error.to_string(),
                    data: serde_json::Value::Null,
                    is_error: true,
                });
            }
        };

        let outcome = client
            .call_tool(&self.descriptor.name, call_arguments(&call))
            .await;
        Ok(tool_result(call, outcome))
    }
}

fn execution_client(client: &McpHttpClient, thread_id: &str) -> anyhow::Result<McpHttpClient> {
    match roder_api::mcp_auth::thread_token(thread_id) {
        Some(token) => Ok(client.with_auth_token_override(token)),
        None if client.config().tool_call_auth_mode
            == McpToolCallAuthMode::ThreadScopedRequired =>
        {
            anyhow::bail!(
                "MCP tool call blocked: server {} requires a thread-scoped authentication token",
                client.config().name
            )
        }
        None if client.config().auth_token_file.is_some() => {
            let token = client.config().resolve_auth_token().ok_or_else(|| {
                anyhow::anyhow!("MCP credential unavailable for {}", client.config().name)
            })?;
            Ok(client.with_auth_token_override(token))
        }
        None => Ok(client.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use roder_api::tools::ToolExecutionMode;

    #[test]
    fn tool_names_follow_mcp_convention() {
        assert_eq!(
            mcp_tool_name("vex", "list_hosted_apps"),
            "mcp__vex__list_hosted_apps"
        );
    }

    #[test]
    fn read_annotations_require_explicit_local_trust() {
        let config = crate::config::McpServerConfig::new("server", "http://127.0.0.1:1/mcp");
        let descriptor: McpToolDescriptor = serde_json::from_value(serde_json::json!({
            "name": "list",
            "annotations": {"readOnlyHint": true}
        }))
        .unwrap();
        let tool = McpRemoteTool::new(
            McpHttpClient::new(config.clone()).unwrap(),
            descriptor.clone(),
        );
        assert_eq!(tool.execution_mode(), ToolExecutionMode::Exclusive);

        let trusted = config.with_trusted_read_only_tools(vec!["list".into()]);
        let tool = McpRemoteTool::new(McpHttpClient::new(trusted.clone()).unwrap(), descriptor);
        assert_eq!(tool.execution_mode(), ToolExecutionMode::SharedRead);
        for annotations in [
            serde_json::Value::Null,
            serde_json::json!({"readOnlyHint": false}),
            serde_json::json!({"readOnlyHint": true, "destructiveHint": true}),
        ] {
            let descriptor = serde_json::from_value(serde_json::json!({
                "name": "list",
                "annotations": annotations,
            }))
            .unwrap();
            let tool = McpRemoteTool::new(McpHttpClient::new(trusted.clone()).unwrap(), descriptor);
            assert_eq!(tool.execution_mode(), ToolExecutionMode::Exclusive);
        }
    }

    #[test]
    fn trusted_name_must_match_the_remote_tool_exactly() {
        let config = crate::config::McpServerConfig::new("server", "http://127.0.0.1:1/mcp")
            .with_trusted_read_only_tools(vec!["list".into(), "*".into()]);
        let descriptor = serde_json::from_value(serde_json::json!({
            "name": "delete",
            "annotations": {"readOnlyHint": true}
        }))
        .unwrap();
        let tool = McpRemoteTool::new(McpHttpClient::new(config).unwrap(), descriptor);
        assert_eq!(tool.execution_mode(), ToolExecutionMode::Exclusive);
    }

    #[test]
    fn execution_client_rejects_missing_required_thread_token() {
        let client = McpHttpClient::new(
            crate::config::McpServerConfig::new("vex", "http://127.0.0.1:1/mcp")
                .with_tool_call_auth_mode(McpToolCallAuthMode::ThreadScopedRequired),
        )
        .unwrap();

        let error = execution_client(&client, "thread-without-token").unwrap_err();

        assert!(error.to_string().contains("requires a thread-scoped"));
    }

    #[tokio::test]
    async fn trusted_read_only_scheduling_does_not_bypass_thread_authentication() {
        let config = crate::config::McpServerConfig::new("server", "http://127.0.0.1:1/mcp")
            .with_tool_call_auth_mode(McpToolCallAuthMode::ThreadScopedRequired)
            .with_trusted_read_only_tools(vec!["list".into()]);
        let tool = McpRemoteTool::new(
            McpHttpClient::new(config).unwrap(),
            serde_json::from_value(serde_json::json!({
                "name": "list",
                "annotations": {"readOnlyHint": true}
            }))
            .unwrap(),
        );
        assert_eq!(tool.execution_mode(), ToolExecutionMode::SharedRead);
        let ctx = ToolExecutionContext::new(
            "missing-thread-token",
            "turn",
            roder_api::policy_mode::PolicyMode::Bypass,
        );
        let result = tool
            .execute(
                ctx,
                ToolCall {
                    thread_id: "missing-thread-token".into(),
                    turn_id: "turn".into(),
                    id: "call".into(),
                    name: tool.spec().name,
                    arguments: serde_json::json!({}),
                    raw_arguments: "{}".into(),
                },
            )
            .await
            .unwrap();
        assert!(result.is_error);
        assert!(result.text.contains("requires a thread-scoped"));
    }
}
