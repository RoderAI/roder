use std::sync::Arc;

use claude_code_sdk_rust::{ClaudeAgentOptions, PermissionMode, PermissionResult};
use roder_api::inference::{
    AgentInferenceRequest, HostedWebSearchConfig, InstructionBundle, ModelSelection, OutputConfig,
    ReasoningConfig, RuntimeHints, ToolCallCompleted, TurnToolExecutor, TurnToolOutcome,
};
use roder_api::tools::{ToolChoice, ToolSpec};

use super::tools::repair_sdk_mcp_input_for_tool;
use super::*;

fn base_request(model: &str, tool_choice: ToolChoice) -> AgentInferenceRequest {
    AgentInferenceRequest {
        model: ModelSelection::roder("claude-code", model),
        instructions: InstructionBundle::default(),
        transcript: Vec::new(),
        tools: Vec::new(),
        tool_choice,
        reasoning: ReasoningConfig::default(),
        output: OutputConfig::default(),
        runtime: RuntimeHints {
            hosted_web_search: HostedWebSearchConfig::disabled(),
            ..RuntimeHints::default()
        },
        metadata: serde_json::json!({}),
    }
}

struct FakeToolExecutor;

#[async_trait::async_trait]
impl TurnToolExecutor for FakeToolExecutor {
    async fn execute(&self, _call: ToolCallCompleted) -> anyhow::Result<TurnToolOutcome> {
        Ok(TurnToolOutcome {
            data: serde_json::Value::Null,
            result: "ok".to_string(),
            is_error: false,
        })
    }
}

fn options_for_tools(names: &[&str]) -> ClaudeAgentOptions {
    let mut request = base_request("opus", ToolChoice::Auto);
    request.tools = names
        .iter()
        .map(|name| ToolSpec {
            name: name.to_string(),
            description: format!("{name} tool"),
            parameters: serde_json::json!({"type": "object", "properties": {}}),
        })
        .collect();
    build_options(
        &ClaudeCodeConfig {
            enable_claude_in_chrome: Some(false),
            ..ClaudeCodeConfig::default()
        },
        &request,
        Some(Arc::new(FakeToolExecutor)),
        None,
        None,
    )
    .unwrap()
}

fn roder_server_tool_names(options: &ClaudeAgentOptions) -> Vec<String> {
    let mut names = options.sdk_mcp_servers["roder"]
        .list_tools()
        .into_iter()
        .map(|tool| tool.name.clone())
        .collect::<Vec<_>>();
    names.sort();
    names
}

#[test]
fn parses_permission_modes() {
    assert!(matches!(
        parse_permission_mode("accept-edits").unwrap(),
        PermissionMode::AcceptEdits
    ));
    assert!(parse_permission_mode("root").is_err());
}

#[test]
fn builds_options_without_running_claude() {
    let mut request = base_request("sonnet", ToolChoice::Auto);
    request.instructions = InstructionBundle {
        system: Some("system".to_string()),
        developer: Some("developer".to_string()),
        developer_context: None,
    };
    request.reasoning = ReasoningConfig {
        enabled: true,
        level: Some("medium".to_string()),
    };
    request.output.max_tokens = Some(1024);
    let options = build_options(
        &ClaudeCodeConfig {
            cli_path: Some("/bin/claude".to_string()),
            permission_mode: Some("default".to_string()),
            setting_sources: Some(vec!["user".to_string(), "project".to_string()]),
            workspace: None,
            reuse_cli_session: None,
            enable_claude_in_chrome: Some(false),
        },
        &request,
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(options.model.as_deref(), Some("sonnet"));
    assert_eq!(options.cli_path.as_deref(), Some("/bin/claude"));
    assert_eq!(
        options.system_prompt.as_deref(),
        Some("system\n\ndeveloper")
    );
    assert_eq!(options.effort.map(|effort| effort.as_cli()), Some("medium"));
    assert_eq!(
        options.max_buffer_size,
        Some(CLAUDE_CODE_STDOUT_MAX_BUFFER_BYTES)
    );
    assert!(options.can_use_tool.is_some());
}

#[test]
fn registers_roder_tools_as_sdk_mcp_server() {
    let mut request = base_request("sonnet", ToolChoice::Auto);
    request.tools = vec![ToolSpec {
        name: "grep".to_string(),
        description: "Search text".to_string(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {"query": {"type": "string"}},
            "required": ["query"],
            "additionalProperties": false
        }),
    }];

    let options = build_options(
        &ClaudeCodeConfig {
            enable_claude_in_chrome: Some(false),
            ..ClaudeCodeConfig::default()
        },
        &request,
        Some(Arc::new(FakeToolExecutor)),
        None,
        None,
    )
    .unwrap();

    assert!(options.mcp_servers.contains_key("roder"));
    assert_eq!(
        options.allowed_tools,
        vec!["ToolSearch", "mcp__roder__Grep"]
    );
    assert_eq!(roder_server_tool_names(&options), vec!["Grep"]);

    // Only ToolSearch is kept enabled among built-in Claude Code tools so MCP
    // tool schemas load on demand instead of eagerly on every turn, while bare
    // built-in coding tools (Read/Bash/Edit/...) remain disabled.
    assert!(options.tools_set);
    assert_eq!(options.tools, vec!["ToolSearch"]);
    // Only the Roder MCP server is loaded, not the user's own servers.
    assert!(options.strict_mcp_config);

    request.tool_choice = ToolChoice::None;
    let options = build_options(
        &ClaudeCodeConfig {
            enable_claude_in_chrome: Some(false),
            ..ClaudeCodeConfig::default()
        },
        &request,
        None,
        None,
        None,
    )
    .unwrap();
    assert!(options.sdk_mcp_servers.is_empty());
    assert!(options.allowed_tools.is_empty());
    // No tools offered: Claude Code's own are off too.
    assert!(options.tools_set);
    assert!(options.tools.is_empty());
    assert!(options.strict_mcp_config);
}

#[tokio::test]
async fn can_use_tool_allows_tool_search_and_roder_mcp_but_denies_bare_builtins() {
    let options = options_for_tools(&["read_file"]);
    let can_use_tool = options.can_use_tool.expect("permission callback set");

    let allow_search = can_use_tool
        .call(
            "ToolSearch".to_string(),
            serde_json::Map::new(),
            claude_code_sdk_rust::ToolPermissionContext::default(),
        )
        .await
        .unwrap();
    assert!(matches!(allow_search, PermissionResult::Allow { .. }));

    let allow_roder = can_use_tool
        .call(
            "mcp__roder__Read".to_string(),
            serde_json::Map::new(),
            claude_code_sdk_rust::ToolPermissionContext::default(),
        )
        .await
        .unwrap();
    assert!(matches!(allow_roder, PermissionResult::Allow { .. }));

    for denied_tool in ["Read", "Bash"] {
        let denied = can_use_tool
            .call(
                denied_tool.to_string(),
                serde_json::Map::new(),
                claude_code_sdk_rust::ToolPermissionContext::default(),
            )
            .await
            .unwrap();
        assert!(
            matches!(denied, PermissionResult::Deny { .. }),
            "bare built-in {denied_tool} must be denied"
        );
    }
}

#[test]
fn offers_claude_code_one_copy_of_each_needed_tool() {
    let options = options_for_tools(&[
        "read_file",
        "edit",
        "spawn_agent",
        "webwright_helper",
        "exec_command",
        "unified_exec",
        "write_stdin",
        "apply_patch",
        "echo",
        "media_generate_video",
        "chrome_click",
        "jev_browse",
        "browser_use_navigate",
        "knowledge_search",
        "webwright.run_script",
        "memory_query",
    ]);

    assert_eq!(
        options.allowed_tools,
        vec![
            "ToolSearch",
            "mcp__roder__Read",
            "mcp__roder__Edit",
            "mcp__roder__spawn_agent",
            "mcp__roder__webwright_helper"
        ]
    );
    assert_eq!(
        roder_server_tool_names(&options),
        vec!["Edit", "Read", "spawn_agent", "webwright_helper"]
    );
}

#[test]
fn keeps_apply_patch_when_it_is_the_only_editing_tool() {
    // Roder's `patch` edit mode offers `apply_patch` without `edit`.
    let options = options_for_tools(&["read_file", "apply_patch"]);
    assert_eq!(
        roder_server_tool_names(&options),
        vec!["Read", "apply_patch"]
    );
}

#[test]
fn built_in_tools_stay_disabled_when_every_roder_tool_is_hidden() {
    let options = options_for_tools(&["chrome_click", "jev_browse"]);
    assert!(options.tools_set);
    assert!(options.tools.is_empty());
    assert!(options.allowed_tools.is_empty());
    assert!(options.sdk_mcp_servers.is_empty());
}

#[test]
fn a_request_without_tools_gets_none_of_claude_codes_own() {
    for tool_choice in [ToolChoice::Auto, ToolChoice::None] {
        let options = build_options(
            &ClaudeCodeConfig {
                enable_claude_in_chrome: Some(true),
                ..ClaudeCodeConfig::default()
            },
            &base_request("opus", tool_choice),
            None,
            None,
            None,
        )
        .unwrap();
        assert!(options.tools_set);
        assert!(options.tools.is_empty());
        assert!(options.allowed_tools.is_empty());
        // Nor the browser, though it still signs in the same way.
        assert!(!options.env.contains_key("CLAUDE_CODE_ENABLE_CFC"));
        assert_eq!(
            options.env.get("ANTHROPIC_API_KEY").map(String::as_str),
            Some("")
        );
    }
}

#[test]
fn system_prompt_drops_browser_routing_for_hidden_browser_tools() {
    let mut request = base_request("opus", ToolChoice::None);
    request.instructions.system = Some("System.".to_string());
    request.instructions.developer = Some("Developer.".to_string());
    request.instructions = roder_api::browser_routing::apply_browser_routing(
        request.instructions,
        ["jev_browse", "chrome_click", "read_file"],
    );
    assert!(
        request
            .instructions
            .developer
            .as_deref()
            .is_some_and(|text| text.contains("## Browser Tool Routing"))
    );
    assert_eq!(
        merged_system_prompt(&request).as_deref(),
        Some("System.\n\nDeveloper.")
    );
}

#[test]
fn classifies_claude_in_chrome_tools() {
    assert!(is_claude_in_chrome_tool("mcp__claude-in-chrome__navigate"));
    assert!(is_claude_in_chrome_tool("mcp__Claude_in_Chrome__read_page"));
    assert!(!is_claude_in_chrome_tool("mcp__roder__shell"));
    assert!(!is_claude_in_chrome_tool("Bash"));
}

#[test]
fn chrome_disabled_sets_no_chrome_env() {
    let options = build_options(
        &ClaudeCodeConfig {
            enable_claude_in_chrome: Some(false),
            ..ClaudeCodeConfig::default()
        },
        &base_request("opus", ToolChoice::None),
        None,
        None,
        None,
    )
    .unwrap();
    assert!(!options.env.contains_key("CLAUDE_CODE_ENABLE_CFC"));
    assert!(!options.env.contains_key("ANTHROPIC_API_KEY"));
    assert!(!options.env.contains_key("ANTHROPIC_AUTH_TOKEN"));
    assert_eq!(
        options
            .env
            .get("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC")
            .map(String::as_str),
        Some("1")
    );
    assert_eq!(
        options
            .env
            .get("CLAUDE_CODE_DISABLE_TERMINAL_TITLE")
            .map(String::as_str),
        Some("1")
    );
}

#[tokio::test]
async fn chrome_enabled_wires_cfc_env_and_authorizes_browser_tools() {
    let mut request = base_request("opus", ToolChoice::Auto);
    request.tools = vec![ToolSpec {
        name: "read_file".to_string(),
        description: "read_file tool".to_string(),
        parameters: serde_json::json!({"type": "object", "properties": {}}),
    }];
    let options = build_options(
        &ClaudeCodeConfig {
            enable_claude_in_chrome: Some(true),
            ..ClaudeCodeConfig::default()
        },
        &request,
        Some(Arc::new(FakeToolExecutor)),
        None,
        None,
    )
    .unwrap();
    // The CLI is told to wire the Claude-in-Chrome MCP server and to ignore
    // API-key auth so it falls back to subscription auth.
    assert_eq!(
        options
            .env
            .get("CLAUDE_CODE_ENABLE_CFC")
            .map(String::as_str),
        Some("1")
    );
    assert_eq!(
        options.env.get("ANTHROPIC_API_KEY").map(String::as_str),
        Some("")
    );
    assert_eq!(
        options.env.get("ANTHROPIC_AUTH_TOKEN").map(String::as_str),
        Some("")
    );

    let can_use_tool = options.can_use_tool.expect("permission callback set");
    let allowed = can_use_tool
        .call(
            "mcp__claude-in-chrome__navigate".to_string(),
            serde_json::Map::new(),
            claude_code_sdk_rust::ToolPermissionContext::default(),
        )
        .await
        .unwrap();
    assert!(matches!(allowed, PermissionResult::Allow { .. }));
}

#[tokio::test]
async fn chrome_disabled_callback_denies_browser_tools() {
    let options = build_options(
        &ClaudeCodeConfig {
            enable_claude_in_chrome: Some(false),
            ..ClaudeCodeConfig::default()
        },
        &base_request("opus", ToolChoice::None),
        None,
        None,
        None,
    )
    .unwrap();
    let can_use_tool = options.can_use_tool.expect("permission callback set");
    let denied = can_use_tool
        .call(
            "mcp__claude-in-chrome__navigate".to_string(),
            serde_json::Map::new(),
            claude_code_sdk_rust::ToolPermissionContext::default(),
        )
        .await
        .unwrap();
    assert!(matches!(denied, PermissionResult::Deny { .. }));
}

#[test]
fn resume_session_id_is_passed_through_to_options() {
    let request = base_request("sonnet", ToolChoice::None);

    let options = build_options(
        &ClaudeCodeConfig::default(),
        &request,
        None,
        None,
        Some("session-123"),
    )
    .unwrap();
    assert_eq!(options.resume.as_deref(), Some("session-123"));

    // Blank/whitespace ids never resume a session.
    let options = build_options(
        &ClaudeCodeConfig::default(),
        &request,
        None,
        None,
        Some("  "),
    )
    .unwrap();
    assert!(options.resume.is_none());
}

#[test]
fn repairs_raw_string_sdk_mcp_input_for_single_required_property() {
    let schema = serde_json::json!({
        "type": "object",
        "properties": {
            "path": { "type": "string" }
        },
        "required": ["path"],
        "additionalProperties": false
    });

    assert_eq!(
        repair_sdk_mcp_input_for_tool(
            serde_json::json!("crates/roder-ext-claude-code"),
            &schema,
            "",
            "",
        ),
        serde_json::json!({"path": "crates/roder-ext-claude-code"})
    );
    assert_eq!(
        repair_sdk_mcp_input_for_tool(serde_json::json!({"path": "Cargo.toml"}), &schema, "", "",),
        serde_json::json!({"path": "Cargo.toml"})
    );
    assert_eq!(
        repair_sdk_mcp_input_for_tool(
            serde_json::json!({"file_path": "README.md"}),
            &schema,
            "",
            "",
        ),
        serde_json::json!({"path": "README.md"})
    );
}

#[test]
fn repairs_array_sdk_mcp_input_for_command_property() {
    let schema = serde_json::json!({
        "type": "object",
        "properties": {
            "command": { "type": "string" }
        },
        "required": ["command"],
        "additionalProperties": false
    });

    assert_eq!(
        repair_sdk_mcp_input_for_tool(serde_json::json!(["ls", "-la"]), &schema, "", ""),
        serde_json::json!({"command": "ls -la"})
    );
}

#[test]
fn maps_claude_native_alias_inputs_to_roder_arguments() {
    let grep_schema = serde_json::json!({
        "type": "object",
        "properties": {
            "query": { "type": "string" },
            "path": { "type": "string" }
        },
        "required": ["query"],
        "additionalProperties": false
    });
    assert_eq!(
        repair_sdk_mcp_input_for_tool(
            serde_json::json!({"pattern": "TokenUsage", "path": "crates", "include": "*.rs"}),
            &grep_schema,
            "Grep",
            "grep",
        ),
        serde_json::json!({"query": "TokenUsage", "path": "crates"})
    );

    let read_schema = serde_json::json!({
        "type": "object",
        "properties": {"path": {"type": "string"}},
        "required": ["path"],
        "additionalProperties": false
    });
    assert_eq!(
        repair_sdk_mcp_input_for_tool(
            serde_json::json!({"file_path": "README.md"}),
            &read_schema,
            "Read",
            "read_file",
        ),
        serde_json::json!({"path": "README.md"})
    );
}

#[test]
fn the_cli_compacts_at_roders_context_window() {
    if std::env::var_os(AUTO_COMPACT_WINDOW_ENV).is_some() {
        return; // The user's own value wins.
    }
    let window = |model: &str, hint: Option<u32>| {
        let mut request = base_request(model, ToolChoice::Auto);
        request.runtime.context_window = hint;
        build_options(&ClaudeCodeConfig::default(), &request, None, None, None)
            .unwrap()
            .env
            .get(AUTO_COMPACT_WINDOW_ENV)
            .cloned()
    };
    assert_eq!(window("claude-opus-5-6", None).as_deref(), Some("500000"));
    assert_eq!(
        window("claude-opus-5-6", Some(1_000_000)).as_deref(),
        Some("1000000")
    );
    assert_eq!(window("not-in-the-catalog", None), None);
}

/// Tools of an MCP server Roder is connected to reach Claude through Roder,
/// unless the CLI connects to that server itself.
#[tokio::test]
async fn offers_mcp_tools_that_only_roder_can_run() {
    let config = ClaudeCodeConfig {
        enable_claude_in_chrome: Some(false),
        ..ClaudeCodeConfig::default()
    };
    let mut request = base_request("sonnet", ToolChoice::Auto);
    let too_long = format!("mcp__mail__{}", "x".repeat(60));
    request.tools = ["mcp__mail__send", "mcp__files__read", &too_long]
        .into_iter()
        .map(|name| ToolSpec {
            name: name.to_string(),
            description: name.to_string(),
            parameters: serde_json::json!({"type": "object"}),
        })
        .collect();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("mcp.json"),
        r#"{"mcpServers":{"files":{"type":"http","url":"http://127.0.0.1:1/mcp"}}}"#,
    )
    .unwrap();

    let options = build_options_with_config_dir(
        &config,
        &request,
        Some(Arc::new(FakeToolExecutor)),
        None,
        Some(dir.path()),
        None,
    )
    .unwrap();

    assert!(options.mcp_servers.contains_key("files"));
    assert_eq!(roder_server_tool_names(&options), vec!["mcp__mail__send"]);
    let allowed = "mcp__roder__mcp__mail__send";
    assert_eq!(options.allowed_tools, vec!["ToolSearch", allowed]);
    let verdict = options
        .can_use_tool
        .expect("permission callback set")
        .call(
            allowed.to_string(),
            serde_json::Map::new(),
            claude_code_sdk_rust::ToolPermissionContext::default(),
        )
        .await
        .unwrap();
    assert!(matches!(verdict, PermissionResult::Allow { .. }));
}

#[test]
fn servers_left_to_roder_are_not_loaded_by_claude() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("mcp.json");
    std::fs::write(
        &file,
        r#"{"mcpServers":{
            "off":{"command":"off-server"},
            "files":{"type":"http","url":"http://127.0.0.1:1/mcp"}
        }}"#,
    )
    .unwrap();
    roder_api::mcp_servers::set_roder_managed([(file, "off".to_string())].into());

    let servers = super::external_mcp::discover_external_mcp_servers(Some(dir.path()), None);

    assert_eq!(servers.keys().collect::<Vec<_>>(), ["files"]);
}
