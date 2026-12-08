use std::sync::Arc;

use claude_code_sdk_rust::mcp::MCPContent;
use claude_code_sdk_rust::{MCPServerConfig, PermissionResult};
use roder_api::inference::{
    AgentInferenceRequest, InferenceEngine, InstructionBundle, ModelSelection, OutputConfig,
    ReasoningConfig, RuntimeHints, ToolCallCompleted, TurnToolExecutor, TurnToolOutcome,
};
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::VIEW_IMAGE_DISPLAY_KEY;
use roder_ext_claude_code::{ClaudeCodeConfig, ClaudeCodeEngine, build_options};
use serde_json::json;

struct ImageReturningExecutor;

#[async_trait::async_trait]
impl TurnToolExecutor for ImageReturningExecutor {
    async fn execute(&self, _call: ToolCallCompleted) -> anyhow::Result<TurnToolOutcome> {
        Ok(TurnToolOutcome {
            result: "Viewing image invoice.png (image/png, 4 bytes).".to_string(),
            data: json!({
                VIEW_IMAGE_DISPLAY_KEY: {
                    "image_url": "data:image/png;base64,iVBORw==",
                    "detail": "auto"
                }
            }),
            is_error: false,
        })
    }
}

fn minimal_request(tools: Vec<ToolSpec>) -> AgentInferenceRequest {
    AgentInferenceRequest {
        model: ModelSelection::roder("claude-code", "claude-opus-5-5"),
        instructions: InstructionBundle::default(),
        transcript: Vec::new(),
        tools,
        tool_choice: ToolChoice::Auto,
        reasoning: ReasoningConfig::default(),
        output: OutputConfig::default(),
        runtime: RuntimeHints::default(),
        metadata: json!({}),
    }
}

#[test]
fn claude_code_engine_advertises_tool_result_image_input() {
    let engine = ClaudeCodeEngine::new(ClaudeCodeConfig::default());
    assert!(engine.tool_result_image_input("claude-opus-5-5"));
}

#[tokio::test]
async fn sdk_mcp_tool_emits_image_block_for_view_image_results() {
    let request = minimal_request(vec![ToolSpec {
        name: "view_image".to_string(),
        description: "View image".to_string(),
        parameters: json!({"type": "object", "properties": {"path": {"type": "string"}}}),
    }]);
    let options = build_options(
        &ClaudeCodeConfig {
            enable_claude_in_chrome: Some(false),
            ..ClaudeCodeConfig::default()
        },
        &request,
        Some(Arc::new(ImageReturningExecutor)),
        None,
        None,
    )
    .unwrap();

    let server = options
        .sdk_mcp_servers
        .get("roder")
        .expect("roder sdk server registered");
    let result = server
        .call_tool("view_image", json!({"path": "invoice.png"}))
        .await;
    assert!(!result.is_error);
    let content = result.content;

    assert_eq!(content.len(), 2);
    assert!(matches!(&content[0], MCPContent::Text { text } if text.contains("invoice.png")));
    assert_eq!(
        content[1],
        MCPContent::Image {
            data: "iVBORw==".to_string(),
            mime_type: "image/png".to_string(),
        }
    );
}

#[tokio::test]
async fn external_mcp_servers_from_workspace_are_registered_and_permitted() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join(".mcp.json"),
        json!({
            "mcpServers": {
                "playwright": {
                    "type": "sse",
                    "url": "http://playwright-mcp:3080/sse"
                },
                "local_stdio": {
                    "command": "node",
                    "args": ["server.js"]
                },
                "roder": {
                    "type": "sse",
                    "url": "http://ignored:1234/sse"
                }
            }
        })
        .to_string(),
    )
    .unwrap();

    let request = minimal_request(vec![ToolSpec {
        name: "read_file".to_string(),
        description: "Read file".to_string(),
        parameters: json!({"type": "object", "properties": {"path": {"type": "string"}}}),
    }]);
    let options = build_options(
        &ClaudeCodeConfig {
            enable_claude_in_chrome: Some(false),
            ..ClaudeCodeConfig::default()
        },
        &request,
        Some(Arc::new(ImageReturningExecutor)),
        Some(tmp.path()),
        None,
    )
    .unwrap();

    assert!(matches!(
        options.mcp_servers.get("playwright"),
        Some(MCPServerConfig::Sse { url, .. }) if url == "http://playwright-mcp:3080/sse"
    ));
    assert!(matches!(
        options.mcp_servers.get("local_stdio"),
        Some(MCPServerConfig::Stdio { command, .. }) if command == "node"
    ));
    assert!(options.sdk_mcp_servers.contains_key("roder"));

    let can_use = options.can_use_tool.as_ref().expect("can_use_tool set");
    let ctx = claude_code_sdk_rust::ToolPermissionContext::default();
    let decision = can_use
        .call(
            "mcp__playwright__browser_navigate".to_string(),
            serde_json::Map::new(),
            ctx.clone(),
        )
        .await
        .unwrap();
    assert!(matches!(decision, PermissionResult::Allow { .. }));

    let denied = can_use
        .call(
            "mcp__unknown__tool".to_string(),
            serde_json::Map::new(),
            ctx,
        )
        .await
        .unwrap();
    assert!(matches!(denied, PermissionResult::Deny { .. }));
}
