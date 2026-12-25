use std::io::{IsTerminal, Write};
use std::path::Path;
use std::sync::Arc;

use claude_code_sdk_rust::{
    ClaudeAgentOptions, EffortLevel, PermissionMode, PermissionResult, SettingSource,
};
use roder_api::catalog::{PROVIDER_CLAUDE_CODE, effective_model_context_window};
use roder_api::inference::{AgentInferenceRequest, TurnToolExecutor};
use roder_api::tools::ToolChoice;

use crate::provider::ClaudeCodeConfig;

mod external_mcp;
#[cfg(test)]
mod tests;
mod tools;

use external_mcp::discover_external_mcp_servers;
use tools::{allowed_claude_tool_names, roder_sdk_mcp_server};

/// Maximum JSON message buffer size (64 MiB) for the Claude Code CLI stdout
/// decoder. The upstream SDK defaults to 1 MiB, which fails mid-turn when a
/// tool call produces large diffs or structured command output.
pub(crate) const CLAUDE_CODE_STDOUT_MAX_BUFFER_BYTES: usize = 64 * 1024 * 1024;

const AUTO_COMPACT_WINDOW_ENV: &str = "CLAUDE_CODE_AUTO_COMPACT_WINDOW";

pub fn build_options(
    config: &ClaudeCodeConfig,
    request: &AgentInferenceRequest,
    tool_executor: Option<Arc<dyn TurnToolExecutor>>,
    cwd: Option<&Path>,
    resume_session_id: Option<&str>,
) -> anyhow::Result<ClaudeAgentOptions> {
    let config_dir = std::env::var_os("RODER_CONFIG_DIR").map(std::path::PathBuf::from);
    build_options_with_config_dir(
        config,
        request,
        tool_executor,
        cwd,
        config_dir.as_deref(),
        resume_session_id,
    )
}

/// Keeps CLI warnings in a log file, such as a daemon's, but off a terminal.
fn log_cli_stderr(line: String) {
    let mut stderr = std::io::stderr();
    if !stderr.is_terminal() {
        let _ = writeln!(stderr, "[claude-code] {line}");
    }
}

pub(crate) fn build_options_with_config_dir(
    config: &ClaudeCodeConfig,
    request: &AgentInferenceRequest,
    tool_executor: Option<Arc<dyn TurnToolExecutor>>,
    cwd: Option<&Path>,
    config_dir: Option<&Path>,
    resume_session_id: Option<&str>,
) -> anyhow::Result<ClaudeAgentOptions> {
    let mut builder = ClaudeAgentOptions::builder()
        .model(request.model.model.clone())
        .include_partial_messages(true)
        .max_buffer_size(CLAUDE_CODE_STDOUT_MAX_BUFFER_BYTES)
        // Without a callback the CLI writes straight to Roder's terminal, over
        // the TUI. With one, a crash also reports what the CLI said last.
        .stderr(log_cli_stderr)
        // Only load the MCP servers Roder passes in. Without this the CLI also
        // loads the user's own MCP servers and claude.ai connectors. Roder's
        // `can_use_tool` callback denies those tools, but their schemas still
        // go into every request: about 160K tokens for a one-line prompt with
        // a set of connectors. Claude-in-Chrome is wired by the CLI itself and
        // still connects under strict mode.
        .strict_mcp_config(true);
    // Resume the persisted CLI session so the `claude` process keeps the prior
    // conversation server-side and applies its own auto-compaction. When set,
    // the provider only sends the new transcript tail as the prompt instead of
    // replaying the whole transcript every turn (which is what overflowed the
    // 1M context window with "Prompt is too long").
    if let Some(session_id) = resume_session_id.filter(|value| !value.trim().is_empty()) {
        builder = builder.resume(session_id.to_string());
    }
    if let Some(cli_path) = config
        .cli_path
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        builder = builder.cli_path(cli_path.to_string());
    }
    if let Some(cwd) = cwd {
        builder = builder.cwd(cwd.display().to_string());
    }
    if let Some(system) = merged_system_prompt(request) {
        builder = builder.system_prompt(system);
    }
    if let Some(mode) = config.permission_mode.as_deref() {
        builder = builder.permission_mode(parse_permission_mode(mode)?);
    }
    if let Some(setting_sources) = &config.setting_sources {
        builder = builder.setting_sources(parse_setting_sources(setting_sources)?);
    }
    if request.reasoning.enabled
        && let Some(level) = request.reasoning.level.as_deref()
        && let Some(effort) = parse_effort_level(level)
    {
        builder = builder.effort(effort);
    }
    if let Some(max_tokens) = request.output.max_tokens {
        let budget = i32::try_from(max_tokens).unwrap_or(i32::MAX);
        builder = builder.max_thinking_tokens(budget);
    }
    // Suppress nonessential Claude Code CLI background traffic (`/api/hello`,
    // feedback access checks) and duplicate automatic `<session>` title side
    // calls unless explicitly configured by the caller.
    if std::env::var_os("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC").is_none() {
        builder = builder.env_var("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
    }
    if std::env::var_os("CLAUDE_CODE_DISABLE_TERMINAL_TITLE").is_none() {
        builder = builder.env_var("CLAUDE_CODE_DISABLE_TERMINAL_TITLE", "1");
    }
    // The CLI owns the resumed session, so only it can keep the conversation
    // inside Roder's window. Its own default differs by model. It caps the
    // value at what the model supports.
    if std::env::var_os(AUTO_COMPACT_WINDOW_ENV).is_none()
        && let Some(window) = request.runtime.context_window.or_else(|| {
            effective_model_context_window(PROVIDER_CLAUDE_CODE, &request.model.model, None)
        })
    {
        builder = builder.env_var(AUTO_COMPACT_WINDOW_ENV, window.to_string());
    }
    // When the Claude-in-Chrome integration is enabled, force the CLI to wire
    // its browser MCP server even in the SDK's headless/streaming mode and blank
    // API-key auth so the CLI falls back to claude.ai subscription auth -- the
    // Chrome integration only connects under subscription auth, and an inherited
    // `ANTHROPIC_API_KEY` would otherwise take precedence and disable it.
    //
    // A request that offers no tools (a title, a summary) keeps the same auth
    // but gets no browser.
    let tools_forbidden = matches!(request.tool_choice, ToolChoice::None);
    let chrome_configured = claude_in_chrome_enabled(config);
    let chrome_enabled = chrome_configured && !tools_forbidden && !request.tools.is_empty();
    if chrome_configured {
        builder = builder
            .env_var("ANTHROPIC_API_KEY", "")
            .env_var("ANTHROPIC_AUTH_TOKEN", "");
    }
    if chrome_enabled {
        builder = builder.env_var("CLAUDE_CODE_ENABLE_CFC", "1");
    }
    let external_mcp_servers = if tools_forbidden {
        Default::default()
    } else {
        discover_external_mcp_servers(config_dir, cwd)
    };
    let external_mcp_prefixes: Vec<String> = external_mcp_servers
        .keys()
        .map(|name| format!("mcp__{name}__"))
        .collect();
    for (name, server_cfg) in external_mcp_servers {
        builder = builder.mcp_server(name, server_cfg);
    }

    let allowed_tool_names = allowed_claude_tool_names(request, &external_mcp_prefixes);
    if tools_forbidden || (request.tools.is_empty() && external_mcp_prefixes.is_empty()) {
        // Without an explicit empty list the CLI turns on all of its own tools
        // (Bash, Read, Edit, ...) and runs those its settings allow without
        // asking `can_use_tool`.
        builder = builder.tools(Vec::new());
        builder = builder.allowed_tools(Vec::new());
    } else {
        // Register the Roder server only when some Roder tool survives the
        // Claude Code filter.
        if !allowed_tool_names.is_empty() {
            let executor = tool_executor.ok_or_else(|| {
                anyhow::anyhow!("Claude Code provider requires a Roder tool executor")
            })?;
            let server = roder_sdk_mcp_server(request, &external_mcp_prefixes, executor);
            builder = builder.sdk_mcp_server("roder", server);
        }
        // Disable every built-in Claude Code tool (Read/Bash/Edit/Glob/...) so
        // the model uses the `mcp__roder__*` tools we advertise through Roder's
        // executor. Keep only Claude Code's built-in `ToolSearch` when MCP
        // tools are attached so the CLI defers MCP schemas and loads them on
        // demand instead of sending every tool schema eagerly on every turn.
        let use_tool_search =
            !allowed_tool_names.is_empty() || chrome_enabled || !external_mcp_prefixes.is_empty();
        if use_tool_search {
            builder = builder.tools(vec!["ToolSearch".to_string()]);
            let mut allowed = Vec::with_capacity(allowed_tool_names.len() + 1);
            allowed.push("ToolSearch".to_string());
            allowed.extend(
                allowed_tool_names
                    .iter()
                    .map(|name| format!("mcp__roder__{name}")),
            );
            builder = builder.allowed_tools(allowed);
        } else {
            builder = builder.tools(Vec::new());
            builder = builder.allowed_tools(Vec::new());
        }
    }
    builder = builder.can_use_tool(move |tool_name, _input, _context| {
        let allowed_tool_names = allowed_tool_names.clone();
        let external_mcp_prefixes = external_mcp_prefixes.clone();
        async move {
            // Allow Claude Code's built-in ToolSearch so deferred MCP schemas
            // can be loaded on demand.
            if tool_name == "ToolSearch" {
                return Ok(PermissionResult::allow());
            }
            // Let the CLI execute its own Claude-in-Chrome browser tools when the
            // integration is enabled; Roder does not mediate these (they drive
            // the user's real browser through the CLI's native host).
            if chrome_enabled && is_claude_in_chrome_tool(&tool_name) {
                return Ok(PermissionResult::allow());
            }
            if external_mcp_prefixes
                .iter()
                .any(|prefix| tool_name.starts_with(prefix))
            {
                return Ok(PermissionResult::allow());
            }
            let Some(claude_tool_name) = tool_name.strip_prefix("mcp__roder__") else {
                return Ok(PermissionResult::deny(format!(
                    "Claude Code tool {tool_name} is not managed by Roder"
                )));
            };
            if allowed_tool_names
                .iter()
                .any(|name| name == claude_tool_name)
            {
                Ok(PermissionResult::allow())
            } else {
                Ok(PermissionResult::deny(format!(
                    "Claude Code tool {tool_name} was not advertised for this Roder turn"
                )))
            }
        }
    });
    Ok(builder.build())
}

/// Tool-name prefixes for the Claude Code "Claude in Chrome" integration. The
/// CLI exposes the browser surface under two server spellings (the Chrome
/// extension and the desktop app), so both are recognized.
const CLAUDE_IN_CHROME_TOOL_PREFIXES: [&str; 2] =
    ["mcp__claude-in-chrome__", "mcp__Claude_in_Chrome__"];

/// Whether `name` is a Claude-in-Chrome browser tool the CLI executes itself.
fn is_claude_in_chrome_tool(name: &str) -> bool {
    CLAUDE_IN_CHROME_TOOL_PREFIXES
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// Resolve whether the Claude-in-Chrome integration should be enabled for this
/// turn: explicit config wins, then the `RODER_CLAUDE_CODE_ENABLE_CHROME` /
/// `CLAUDE_CODE_ENABLE_CHROME` env overrides, then auto-detection of a local
/// Claude-in-Chrome setup.
fn claude_in_chrome_enabled(config: &ClaudeCodeConfig) -> bool {
    if let Some(explicit) = config.enable_claude_in_chrome {
        return explicit;
    }
    if let Some(value) = env_flag("RODER_CLAUDE_CODE_ENABLE_CHROME")
        .or_else(|| env_flag("CLAUDE_CODE_ENABLE_CHROME"))
    {
        return value;
    }
    detect_claude_in_chrome_setup()
}

/// Parse a boolean-ish environment flag. Returns `None` when unset or
/// unrecognized so callers can fall back to the next signal.
fn env_flag(key: &str) -> Option<bool> {
    let raw = std::env::var(key).ok()?;
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" | "" => Some(false),
        _ => None,
    }
}

/// Best-effort detection of a local Claude-in-Chrome setup by inspecting the
/// Claude Code config file (`$CLAUDE_CONFIG_DIR/.claude.json` or
/// `~/.claude.json`). Returns false when the file is missing or unreadable.
fn detect_claude_in_chrome_setup() -> bool {
    let Some(path) = claude_config_path() else {
        return false;
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    let default_enabled = value
        .get("claudeInChromeDefaultEnabled")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let paired = value
        .get("chromeExtension")
        .and_then(|ext| ext.get("pairedDeviceId"))
        .map(|id| !id.is_null())
        .unwrap_or(false);
    default_enabled || paired
}

/// Path to the Claude Code config JSON, honoring `CLAUDE_CONFIG_DIR`.
fn claude_config_path() -> Option<std::path::PathBuf> {
    if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR") {
        return Some(std::path::PathBuf::from(dir).join(".claude.json"));
    }
    let home = std::env::var_os("HOME")?;
    Some(std::path::PathBuf::from(home).join(".claude.json"))
}

fn merged_system_prompt(request: &AgentInferenceRequest) -> Option<String> {
    // Core adds browser routing guidance for Roder's browser tool families.
    // Claude Code is offered none of them (it has Claude-in-Chrome), so the
    // guidance would name tools the model cannot call.
    let developer = request
        .instructions
        .developer
        .as_deref()
        .map(roder_api::browser_routing::strip_browser_routing)
        .filter(|text| !text.trim().is_empty());
    match (request.instructions.system.as_deref(), developer.as_deref()) {
        (Some(system), Some(developer)) => Some(format!("{system}\n\n{developer}")),
        (Some(system), None) => Some(system.to_string()),
        (None, Some(developer)) => Some(developer.to_string()),
        (None, None) => None,
    }
}

/// Maps a Roder reasoning level to the SDK's `EffortLevel`, returning `None`
/// for unrecognized values so the `--effort` flag is simply omitted.
fn parse_effort_level(value: &str) -> Option<EffortLevel> {
    match value.trim().to_ascii_lowercase().as_str() {
        "low" | "minimal" => Some(EffortLevel::Low),
        "medium" => Some(EffortLevel::Medium),
        "high" => Some(EffortLevel::High),
        "xhigh" | "very-high" | "veryhigh" => Some(EffortLevel::Xhigh),
        "max" | "maximum" => Some(EffortLevel::Max),
        _ => None,
    }
}

pub fn parse_permission_mode(value: &str) -> anyhow::Result<PermissionMode> {
    match value.trim().to_ascii_lowercase().replace('_', "-").as_str() {
        "default" => Ok(PermissionMode::Default),
        "accept-edits" | "acceptedits" => Ok(PermissionMode::AcceptEdits),
        "bypass-permissions" | "bypasspermissions" => Ok(PermissionMode::BypassPermissions),
        "dont-ask" | "dontask" => Ok(PermissionMode::DontAsk),
        "auto" => Ok(PermissionMode::Auto),
        other => anyhow::bail!(
            "unsupported Claude Code permission mode {other:?}; expected default, accept-edits, bypass-permissions, dont-ask, or auto"
        ),
    }
}

pub fn parse_setting_sources(values: &[String]) -> anyhow::Result<Vec<SettingSource>> {
    values
        .iter()
        .map(|value| match value.trim().to_ascii_lowercase().as_str() {
            "user" => Ok(SettingSource::User),
            "project" => Ok(SettingSource::Project),
            "local" => Ok(SettingSource::Local),
            other => anyhow::bail!(
                "unsupported Claude Code setting source {other:?}; expected user, project, or local"
            ),
        })
        .collect()
}
