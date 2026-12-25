use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use claude_code_sdk_rust::mcp::{MCPContent, SdkMcpTool, SimpleMCPServer};
use roder_api::inference::{AgentInferenceRequest, ToolCallCompleted, TurnToolExecutor};

/// Roder tools that are not offered to Claude Code. Every advertised tool
/// schema is sent on every request, so each extra tool costs tokens on every
/// turn.
///
/// - `exec_command`, `unified_exec` and `write_stdin` are Codex-style PTY shells.
///   Claude uses `Bash`.
/// - `echo` and `media_generate_video` are test fixtures.
///
/// `apply_patch` (the Codex patch format) is handled separately: it is hidden
/// only when `edit` is also offered, because in Roder's `patch` edit mode it is
/// the only editing tool.
const TOOLS_HIDDEN_FROM_CLAUDE: [&str; 5] = [
    "exec_command",
    "unified_exec",
    "write_stdin",
    "echo",
    "media_generate_video",
];

/// Prefixes of Roder tool families that are not offered to Claude Code.
/// Claude Code already has its own browser through Claude-in-Chrome, so the
/// Roder browser stacks (`chrome_*`, `jev_*`, `browser_use_*`, `webwright.*`)
/// would be extra copies. The other families are specialist tools.
const TOOL_PREFIXES_HIDDEN_FROM_CLAUDE: [&str; 6] = [
    "chrome_",
    "jev_",
    "browser_use_",
    "knowledge_",
    "webwright.",
    "memory_",
];

/// The longest tool name every Claude model accepts. One longer name fails
/// the whole request.
const MAX_TOOL_NAME_LEN: usize = 64;

/// Whether a Roder tool is offered to Claude Code.
///
/// `direct_mcp_prefixes` are the MCP servers the CLI connects to by itself:
/// Roder's copies of their tools would be extra. Tools of any other MCP
/// server have only Roder to run them, for example when the host removed
/// `mcp.json` after Roder connected, or gives each thread its own token.
fn exposed_to_claude(name: &str, direct_mcp_prefixes: &[String]) -> bool {
    if name.starts_with("mcp__") {
        return !direct_mcp_prefixes
            .iter()
            .any(|prefix| name.starts_with(prefix))
            && "mcp__roder__".len() + name.len() <= MAX_TOOL_NAME_LEN;
    }
    !TOOLS_HIDDEN_FROM_CLAUDE.contains(&name)
        && !TOOL_PREFIXES_HIDDEN_FROM_CLAUDE
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

fn claude_tool_specs<'a>(
    request: &'a AgentInferenceRequest,
    direct_mcp_prefixes: &'a [String],
) -> impl Iterator<Item = &'a roder_api::tools::ToolSpec> {
    let has_edit = request.tools.iter().any(|tool| tool.name == "edit");
    request.tools.iter().filter(move |tool| {
        exposed_to_claude(&tool.name, direct_mcp_prefixes)
            && !(has_edit && tool.name == "apply_patch")
    })
}

pub(super) fn allowed_claude_tool_names(
    request: &AgentInferenceRequest,
    direct_mcp_prefixes: &[String],
) -> Vec<String> {
    claude_tool_specs(request, direct_mcp_prefixes)
        .map(|tool| claude_name_for_roder_tool(&tool.name).to_string())
        .collect()
}

pub(super) fn roder_sdk_mcp_server(
    request: &AgentInferenceRequest,
    direct_mcp_prefixes: &[String],
    executor: Arc<dyn TurnToolExecutor>,
) -> SimpleMCPServer {
    let tools = claude_tool_specs(request, direct_mcp_prefixes)
        .map(|spec| {
            sdk_tool_for_spec(
                claude_name_for_roder_tool(&spec.name).to_string(),
                spec.name.clone(),
                spec.description.clone(),
                spec.parameters.clone(),
                Arc::clone(&executor),
            )
        })
        .collect();
    claude_code_sdk_rust::mcp::create_sdk_mcp_server("roder", tools)
}

/// Monotonic counter making every claude-code tool-call id unique across the
/// process, so repeated calls of the same tool render as distinct rows.
static NEXT_TOOL_CALL_SEQ: AtomicU64 = AtomicU64::new(0);

fn sdk_tool_for_spec(
    claude_name: String,
    roder_name: String,
    description: String,
    schema: serde_json::Value,
    executor: Arc<dyn TurnToolExecutor>,
) -> SdkMcpTool {
    let call_schema = schema.clone();
    let handler_name = claude_name.clone();
    SdkMcpTool::new_async(claude_name, description, schema, None, move |input| {
        let input = repair_sdk_mcp_input_for_tool(input, &call_schema, &handler_name, &roder_name);
        // Each invocation must carry a unique tool-call id. The TUI and
        // runtime key tool-call rows by id, so reusing a name-derived id
        // (e.g. `claude-code-Bash`) collapses every later call of the same
        // tool into the first row and only the first one ever renders.
        let seq = NEXT_TOOL_CALL_SEQ.fetch_add(1, Ordering::Relaxed);
        let call = ToolCallCompleted {
            id: format!("claude-code-{handler_name}-{seq}"),
            name: roder_name.clone(),
            arguments: input.to_string(),
        };
        let executor = Arc::clone(&executor);
        async move {
            match executor.execute(call).await {
                Ok(outcome) => {
                    let text = if outcome.is_error {
                        format!("Tool returned an error:\n{}", outcome.result)
                    } else {
                        outcome.result
                    };
                    let mut content = vec![MCPContent::Text { text }];
                    if !outcome.is_error
                        && let Some(image) = extract_mcp_image_content(&outcome.data)
                    {
                        content.push(image);
                    }
                    Ok(content)
                }
                Err(err) => Err(err.to_string()),
            }
        }
    })
    // Claude calls the aliases with its native argument shapes (`file_path`,
    // argv arrays), which `repair_sdk_mcp_input_for_tool` maps onto Roder's
    // schema, so the SDK must not reject them against that schema first.
    .validate_input(false)
}

/// The name Claude Code sees for a Roder tool. Core tools use Claude Code's
/// native names, which the model is trained on. Calls still run the Roder tool.
fn claude_name_for_roder_tool(name: &str) -> &str {
    match name {
        "shell" => "Bash",
        "read_file" => "Read",
        "list_files" => "LS",
        "grep" => "Grep",
        "glob" => "Glob",
        "write_file" => "Write",
        "edit" => "Edit",
        "multi_edit" => "MultiEdit",
        other => other,
    }
}

fn retain_schema_properties(
    object: &mut serde_json::Map<String, serde_json::Value>,
    schema: &serde_json::Value,
) {
    let Some(properties) = schema
        .get("properties")
        .and_then(serde_json::Value::as_object)
    else {
        return;
    };
    object.retain(|key, _| properties.contains_key(key));
}

pub(super) fn repair_sdk_mcp_input_for_tool(
    input: serde_json::Value,
    schema: &serde_json::Value,
    claude_name: &str,
    roder_name: &str,
) -> serde_json::Value {
    if let Some(mut object) = input.as_object().cloned() {
        normalize_claude_tool_input_aliases(&mut object, claude_name, roder_name);
        normalize_sdk_mcp_aliases(&mut object, schema);
        retain_schema_properties(&mut object, schema);
        return serde_json::Value::Object(object);
    }
    let Some(required) = schema.get("required").and_then(serde_json::Value::as_array) else {
        return input;
    };
    let [only_required] = required.as_slice() else {
        return input;
    };
    let Some(property) = only_required.as_str() else {
        return input;
    };
    let value = if property == "command" {
        command_value_from_sdk_mcp_input(input)
    } else {
        input
    };
    serde_json::json!({ property: value })
}

fn normalize_claude_tool_input_aliases(
    object: &mut serde_json::Map<String, serde_json::Value>,
    claude_name: &str,
    roder_name: &str,
) {
    match (claude_name, roder_name) {
        ("Read", "read_file")
        | ("Write", "write_file")
        | ("Edit", "edit")
        | ("MultiEdit", "multi_edit") => move_key_if_missing(object, "file_path", "path"),
        ("Grep", "grep") => move_key_if_missing(object, "pattern", "query"),
        _ => {}
    }
}

fn move_key_if_missing(
    object: &mut serde_json::Map<String, serde_json::Value>,
    from: &str,
    to: &str,
) {
    if !object.contains_key(to)
        && let Some(value) = object.remove(from)
    {
        object.insert(to.to_string(), value);
    }
}

fn command_value_from_sdk_mcp_input(input: serde_json::Value) -> serde_json::Value {
    let Some(items) = input.as_array() else {
        return input;
    };
    let command = items
        .iter()
        .map(|item| match item {
            serde_json::Value::String(text) => text.clone(),
            other => other.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ");
    serde_json::Value::String(command)
}

fn normalize_sdk_mcp_aliases(
    object: &mut serde_json::Map<String, serde_json::Value>,
    schema: &serde_json::Value,
) {
    if schema
        .get("properties")
        .and_then(serde_json::Value::as_object)
        .is_some_and(|properties| properties.contains_key("path"))
        && !object.contains_key("path")
        && let Some(value) = object.remove("file_path")
    {
        object.insert("path".to_string(), value);
    }
}

pub(super) fn extract_mcp_image_content(data: &serde_json::Value) -> Option<MCPContent> {
    let url = data
        .get(roder_api::transcript::VIEW_IMAGE_DISPLAY_KEY)
        .and_then(|value| value.get("image_url"))
        .and_then(serde_json::Value::as_str)
        .or_else(|| {
            data.get("attachment")
                .and_then(|value| value.get("dataUrl"))
                .and_then(serde_json::Value::as_str)
        })?;
    let rest = url.strip_prefix("data:")?;
    let (mime_type, payload) = rest.split_once(";base64,")?;
    if mime_type.is_empty() || payload.is_empty() {
        return None;
    }
    Some(MCPContent::image(payload, mime_type))
}
