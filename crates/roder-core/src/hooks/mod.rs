//! Local Codex-compatible hook discovery and dispatch.
//!
//! `.roder/hooks.json` takes precedence over `.codex/hooks.json`. Hook failures
//! are diagnostic and fail open; only an explicit `PreToolUse` deny blocks a
//! tool call.

mod runner;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use roder_api::events::{HookRunRecorded, RoderEvent, ThreadId, TurnId};
use roder_api::tools::ToolCall;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use time::OffsetDateTime;

use crate::runtime::Runtime;
use runner::run_handler;

pub(super) const DEFAULT_TIMEOUT_SECONDS: u64 = 10;
pub(super) const MAX_OUTPUT_BYTES: usize = 8 * 1024;
pub(super) const DEFAULT_DENIAL_REASON: &str = "denied by PreToolUse hook";

#[derive(Debug, Clone, Serialize)]
pub struct HookInspection {
    pub source: String,
    pub path: PathBuf,
    pub event_count: usize,
    pub handler_count: usize,
}

#[derive(Debug, Clone)]
pub enum PreToolUseResult {
    /// `Some` only when a hook rewrote the tool input; `None` leaves the call
    /// (and its original `raw_arguments`) exactly as the model produced it.
    Continue(Option<Value>),
    Denied(String),
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct HooksFile {
    #[serde(default)]
    hooks: HookEvents,
}

#[derive(Debug, Default, Clone, Deserialize)]
struct HookEvents {
    #[serde(rename = "PreToolUse", default)]
    pre_tool_use: Vec<MatcherGroup>,
    #[serde(rename = "PermissionRequest", default)]
    permission_request: Vec<MatcherGroup>,
    #[serde(rename = "PostToolUse", default)]
    post_tool_use: Vec<MatcherGroup>,
    #[serde(rename = "PreCompact", default)]
    pre_compact: Vec<MatcherGroup>,
    #[serde(rename = "PostCompact", default)]
    post_compact: Vec<MatcherGroup>,
    #[serde(rename = "SessionStart", default)]
    session_start: Vec<MatcherGroup>,
    #[serde(rename = "SessionEnd", default)]
    session_end: Vec<MatcherGroup>,
    #[serde(rename = "UserPromptSubmit", default)]
    user_prompt_submit: Vec<MatcherGroup>,
    #[serde(rename = "SubagentStart", default)]
    subagent_start: Vec<MatcherGroup>,
    #[serde(rename = "SubagentStop", default)]
    subagent_stop: Vec<MatcherGroup>,
    #[serde(rename = "Stop", default)]
    stop: Vec<MatcherGroup>,
}

impl HookEvents {
    fn all_groups(&self) -> [&[MatcherGroup]; 11] {
        [
            &self.pre_tool_use,
            &self.permission_request,
            &self.post_tool_use,
            &self.pre_compact,
            &self.post_compact,
            &self.session_start,
            &self.session_end,
            &self.user_prompt_submit,
            &self.subagent_start,
            &self.subagent_stop,
            &self.stop,
        ]
    }

    fn groups_for(&self, event: &str) -> &[MatcherGroup] {
        match event {
            "PreToolUse" => &self.pre_tool_use,
            "PermissionRequest" => &self.permission_request,
            "PostToolUse" => &self.post_tool_use,
            "PreCompact" => &self.pre_compact,
            "PostCompact" => &self.post_compact,
            "SessionStart" => &self.session_start,
            "SessionEnd" => &self.session_end,
            "UserPromptSubmit" => &self.user_prompt_submit,
            "SubagentStart" => &self.subagent_start,
            "SubagentStop" => &self.subagent_stop,
            "Stop" => &self.stop,
            _ => &[],
        }
    }

    fn event_count(&self) -> usize {
        self.all_groups()
            .into_iter()
            .filter(|groups| !groups.is_empty())
            .count()
    }

    fn handler_count(&self) -> usize {
        self.all_groups()
            .into_iter()
            .flatten()
            .map(|group| group.hooks.len())
            .sum()
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct MatcherGroup {
    #[serde(default)]
    matcher: Option<String>,
    #[serde(default)]
    hooks: Vec<HookHandler>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type")]
pub(super) enum HookHandler {
    #[serde(rename = "command")]
    Command {
        command: String,
        #[serde(default, rename = "commandWindows", alias = "command_windows")]
        command_windows: Option<String>,
        #[serde(default, rename = "timeout")]
        timeout_seconds: Option<u64>,
        #[serde(default, rename = "statusMessage")]
        status_message: Option<String>,
        #[serde(default, rename = "async")]
        asynchronous: bool,
        #[serde(default, rename = "additionalContextLimit")]
        additional_context_limit: Option<usize>,
    },
    #[serde(rename = "mcp_tool")]
    McpTool {
        server: String,
        tool: String,
        #[serde(default)]
        input: Map<String, Value>,
        #[serde(default, rename = "timeout")]
        timeout_seconds: Option<u64>,
        #[serde(default, rename = "statusMessage")]
        status_message: Option<String>,
    },
    #[serde(rename = "prompt")]
    Prompt {
        #[serde(default)]
        prompt: Option<String>,
    },
    #[serde(rename = "agent")]
    Agent {
        #[serde(default)]
        prompt: Option<String>,
    },
}

pub fn inspect(workspace: impl AsRef<Path>) -> Option<HookInspection> {
    let (path, source) = hooks_path(workspace.as_ref())?;
    let file: HooksFile = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
    Some(HookInspection {
        source: source.to_string(),
        path,
        event_count: file.hooks.event_count(),
        handler_count: file.hooks.handler_count(),
    })
}

pub async fn run_pre_tool_use(
    runtime: &Runtime,
    thread_id: &ThreadId,
    turn_id: &TurnId,
    workspace: Option<&str>,
    call: &ToolCall,
) -> PreToolUseResult {
    let (handlers, problems) = matching_handlers(workspace, "PreToolUse", Some(&call.name));
    report_matcher_problems(runtime, thread_id, turn_id, call, "PreToolUse", problems);
    let mut rewritten: Option<Value> = None;
    for handler in handlers {
        let payload = hook_payload(
            thread_id,
            turn_id,
            workspace,
            "PreToolUse",
            call,
            rewritten.clone().unwrap_or_else(|| call.arguments.clone()),
        );
        let outcome = run_handler(
            runtime,
            thread_id,
            turn_id,
            call,
            "PreToolUse",
            &handler,
            &payload,
        )
        .await;
        if let Some(denial) = outcome.denial {
            return PreToolUseResult::Denied(denial);
        }
        if let Some(updated) = outcome.updated_input {
            rewritten = Some(updated);
        }
    }
    PreToolUseResult::Continue(rewritten)
}

pub async fn run_post_tool_use(
    runtime: &Runtime,
    thread_id: &ThreadId,
    turn_id: &TurnId,
    workspace: Option<&str>,
    call: &ToolCall,
    output: &str,
) {
    let payload = hook_payload(
        thread_id,
        turn_id,
        workspace,
        "PostToolUse",
        call,
        json!({"toolOutput": output}),
    );
    let (handlers, problems) = matching_handlers(workspace, "PostToolUse", Some(&call.name));
    report_matcher_problems(runtime, thread_id, turn_id, call, "PostToolUse", problems);
    for handler in handlers {
        let _ = run_handler(
            runtime,
            thread_id,
            turn_id,
            call,
            "PostToolUse",
            &handler,
            &payload,
        )
        .await;
    }
}

pub async fn run_lifecycle(
    runtime: &Runtime,
    thread_id: &ThreadId,
    turn_id: &TurnId,
    workspace: Option<&str>,
    event: &str,
    matcher: Option<&str>,
    input: Value,
) {
    let call = ToolCall {
        id: format!("hook-{event}"),
        name: matcher.unwrap_or(event).to_string(),
        raw_arguments: input.to_string(),
        arguments: input.clone(),
        thread_id: thread_id.clone(),
        turn_id: turn_id.clone(),
    };
    let payload = hook_payload(thread_id, turn_id, workspace, event, &call, input);
    let (handlers, problems) = matching_handlers(workspace, event, matcher);
    report_matcher_problems(runtime, thread_id, turn_id, &call, event, problems);
    for handler in handlers {
        let _ = run_handler(
            runtime, thread_id, turn_id, &call, event, &handler, &payload,
        )
        .await;
    }
}

fn report_matcher_problems(
    runtime: &Runtime,
    thread_id: &ThreadId,
    turn_id: &TurnId,
    call: &ToolCall,
    event: &str,
    problems: Vec<String>,
) {
    for problem in problems {
        runtime
            .bus
            .emit(RoderEvent::HookRunRecorded(HookRunRecorded {
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                tool_id: call.id.clone(),
                tool_name: call.name.clone(),
                hook_event_name: event.to_string(),
                handler_type: "matcher".to_string(),
                status: "failed".to_string(),
                detail: problem,
                output: None,
                timestamp: OffsetDateTime::now_utc(),
            }));
    }
}

fn hook_payload(
    thread_id: &str,
    turn_id: &str,
    workspace: Option<&str>,
    event: &str,
    call: &ToolCall,
    input: Value,
) -> Value {
    json!({"hookEventName": event, "sessionId": thread_id, "turnId": turn_id, "cwd": workspace.unwrap_or(""), "workspaceRoot": workspace.unwrap_or(""), "toolName": call.name, "toolUseId": call.id, "toolInput": input})
}

fn matching_handlers(
    workspace: Option<&str>,
    event: &str,
    matcher_input: Option<&str>,
) -> (Vec<HookHandler>, Vec<String>) {
    let Some((path, _)) = workspace.and_then(|workspace| hooks_path(Path::new(workspace))) else {
        return (Vec::new(), Vec::new());
    };
    let Some(file) = load_hooks_file(&path) else {
        return (Vec::new(), Vec::new());
    };
    let mut handlers = Vec::new();
    let mut problems = Vec::new();
    for group in file.hooks.groups_for(event) {
        match matcher_matches(group.matcher.as_deref(), matcher_input) {
            Ok(true) => handlers.extend(group.hooks.iter().cloned()),
            Ok(false) => {}
            Err(problem) => problems.push(problem),
        }
    }
    (handlers, problems)
}

fn load_hooks_file(path: &Path) -> Option<HooksFile> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<HashMap<PathBuf, CachedHooksFile>>> =
        std::sync::OnceLock::new();
    let metadata = std::fs::metadata(path).ok()?;
    let stamp = (
        metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|since| since.as_nanos()),
        metadata.len(),
    );

    let cache = CACHE.get_or_init(Default::default);
    if let Ok(cache) = cache.lock()
        && let Some(cached) = cache.get(path)
        && cached.stamp == stamp
    {
        return Some(cached.file.clone());
    }

    let file = serde_json::from_slice::<HooksFile>(&std::fs::read(path).ok()?).ok()?;
    if let Ok(mut cache) = cache.lock() {
        cache.insert(
            path.to_path_buf(),
            CachedHooksFile {
                stamp,
                file: file.clone(),
            },
        );
    }
    Some(file)
}

struct CachedHooksFile {
    stamp: (Option<u128>, u64),
    file: HooksFile,
}

fn matcher_matches(matcher: Option<&str>, input: Option<&str>) -> Result<bool, String> {
    let Some(matcher) = matcher else {
        return Ok(true);
    };
    let regex = regex::Regex::new(matcher)
        .map_err(|error| format!("invalid matcher {matcher:?}: {error}"))?;
    Ok(input.is_some_and(|input| regex.is_match(input)))
}

pub(super) fn hooks_path(workspace: &Path) -> Option<(PathBuf, &'static str)> {
    let roder = workspace.join(".roder/hooks.json");
    if roder.is_file() {
        return Some((roder, "roder"));
    }
    let codex = workspace.join(".codex/hooks.json");
    codex.is_file().then_some((codex, "codex"))
}

pub(super) fn expand_input(input: &Value, payload: &Value) -> Value {
    match input {
        Value::String(value) => Value::String(expand_string(value, payload)),
        Value::Array(values) => Value::Array(
            values
                .iter()
                .map(|value| expand_input(value, payload))
                .collect(),
        ),
        Value::Object(values) => Value::Object(
            values
                .iter()
                .map(|(key, value)| (key.clone(), expand_input(value, payload)))
                .collect(),
        ),
        value => value.clone(),
    }
}

pub(super) fn expand_string(value: &str, payload: &Value) -> String {
    let mut result = value.to_string();
    for (key, replacement) in [
        ("tool_input", payload.get("toolInput")),
        ("tool_name", payload.get("toolName")),
    ] {
        if let Some(replacement) = replacement {
            result = result.replace(
                &format!("${{{key}}}"),
                replacement.as_str().unwrap_or(&replacement.to_string()),
            );
        }
    }
    result
}

pub(super) fn truncate(value: &str, limit: Option<usize>) -> String {
    let budget = limit.unwrap_or(MAX_OUTPUT_BYTES).min(MAX_OUTPUT_BYTES);
    if value.len() <= budget {
        return value.to_string();
    }
    let mut end = budget;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    value[..end].to_string()
}
