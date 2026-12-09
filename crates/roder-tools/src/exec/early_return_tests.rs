//! Exec tools return as soon as the process exits instead of sleeping for the
//! whole yield, and still return the output written before the exit.

use std::sync::Arc;
use std::time::{Duration, Instant};

use roder_api::tools::ToolExecutor;
use serde_json::json;

use super::session::ExecSessionManager;
use super::tests::{call, context, temp_workspace};
use super::unified::UnifiedExecTool;
use super::{ExecCommandTool, WriteStdinTool};
use crate::workspace::Workspace;

struct Tools {
    root: std::path::PathBuf,
    exec: ExecCommandTool,
    stdin: WriteStdinTool,
    unified: UnifiedExecTool,
}

impl Tools {
    fn new(prefix: &str) -> Self {
        let root = temp_workspace(prefix);
        std::fs::create_dir_all(&root).unwrap();
        let manager = Arc::new(ExecSessionManager::default());
        let workspace = Workspace::new(root.clone()).unwrap();
        Self {
            exec: ExecCommandTool {
                workspace: workspace.clone(),
                manager: manager.clone(),
                command_shell: "/bin/sh".to_string(),
                backend: None,
            },
            stdin: WriteStdinTool {
                manager: manager.clone(),
                backend: None,
            },
            unified: UnifiedExecTool {
                workspace,
                manager,
                command_shell: "/bin/sh".to_string(),
                backend: None,
            },
            root,
        }
    }

    async fn exec(&self, args: serde_json::Value) -> roder_api::tools::ToolResult {
        self.exec
            .execute(context(&self.root), call("exec_command", args))
            .await
            .unwrap()
    }

    async fn unified(&self, args: serde_json::Value) -> roder_api::tools::ToolResult {
        self.unified
            .execute(context(&self.root), call("unified_exec", args))
            .await
            .unwrap()
    }
}

impl Drop for Tools {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[tokio::test]
async fn exec_command_returns_on_exit_instead_of_sleeping_the_full_yield() {
    let tools = Tools::new("roder-exec-early-true");
    let started = Instant::now();
    let result = tools
        .exec(json!({ "cmd": "true", "yield_time_ms": 30_000, "login": false }))
        .await;

    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(result.data["status"], "completed");
}

#[tokio::test]
async fn early_return_still_drains_output_written_before_exit() {
    let tools = Tools::new("roder-exec-early-output");
    let started = Instant::now();
    let result = tools
        .exec(json!({
            "cmd": "printf one; printf two >&2",
            "yield_time_ms": 30_000,
            "login": false
        }))
        .await;

    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(result.data["status"], "completed");
    let output = result.data["aggregated_output"].as_str().unwrap();
    assert!(output.contains("one") && output.contains("two"), "{output}");
}

#[tokio::test]
async fn background_job_holding_stdout_delays_the_return_only_by_the_settle_window() {
    let tools = Tools::new("roder-exec-early-bg");
    let started = Instant::now();
    let result = tools
        .exec(json!({
            "cmd": "sleep 30 & echo bgpid=$!; echo started",
            "yield_time_ms": 30_000,
            "login": false
        }))
        .await;

    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(result.data["status"], "completed");
    let output = result.data["aggregated_output"].as_str().unwrap();
    assert!(output.contains("started"), "{output}");
    if let Some(pid) = output.lines().find_map(|line| line.strip_prefix("bgpid=")) {
        let _ = std::process::Command::new("kill").arg(pid.trim()).status();
    }
}

#[tokio::test]
async fn write_stdin_poll_returns_when_the_session_exits() {
    let tools = Tools::new("roder-exec-early-poll");
    let first = tools
        .exec(json!({
            "cmd": "sleep 0.3; echo done",
            "yield_time_ms": 10,
            "login": false
        }))
        .await;
    assert_eq!(first.data["status"], "running");
    let session_id = first.data["session_id"].as_u64().unwrap();

    let started = Instant::now();
    let polled = tools
        .stdin
        .execute(
            context(&tools.root),
            call(
                "write_stdin",
                json!({ "session_id": session_id, "yield_time_ms": 30_000 }),
            ),
        )
        .await
        .unwrap();

    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(polled.data["status"], "completed");
    assert_eq!(polled.data["aggregated_output"], "done");
}

#[tokio::test]
async fn unified_exec_polls_a_session_with_empty_input() {
    let tools = Tools::new("roder-unified-exec-poll");
    let first = tools
        .unified(json!({ "input": "sleep 0.3; echo u-done", "timeout_ms": 10 }))
        .await;
    assert_eq!(first.data["status"], "running");
    let session_id = first.data["session_id"].clone();

    let started = Instant::now();
    let polled = tools
        .unified(json!({ "input": "", "session_id": session_id, "timeout_ms": 30_000 }))
        .await;

    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(!polled.is_error, "{}", polled.text);
    assert_eq!(polled.data["status"], "completed");
    assert_eq!(polled.data["aggregated_output"], "u-done");
}

#[tokio::test]
async fn unified_exec_still_requires_input_to_start_a_session() {
    let tools = Tools::new("roder-unified-exec-empty-start");
    let err = tools
        .unified
        .execute(
            context(&tools.root),
            call("unified_exec", json!({ "input": "  " })),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("input is required"), "{err}");
}

#[tokio::test]
async fn timed_out_exec_reports_its_timeout_in_the_text() {
    let tools = Tools::new("roder-exec-timeout-text");
    let result = tools
        .exec(json!({
            "cmd": "echo partial; sleep 30",
            "timeout_ms": 300,
            "yield_time_ms": 30_000,
            "login": false
        }))
        .await;

    assert_eq!(result.data["status"], "timed_out");
    assert!(result.text.contains("partial"), "{}", result.text);
    assert!(
        result.text.contains("Timeout: killed after 300 ms"),
        "{}",
        result.text
    );
}
