use std::sync::Arc;

use roder_api::events::{ThreadId, TurnId};
use roder_api::policy_mode::PolicyMode;
use roder_api::tools::{
    LocalProcessRunnerHandle, LocalWorkspaceHandle, ToolCall, ToolExecutionContext, ToolExecutor,
};
use serde_json::json;

use super::remote::normalized_remote_timeout_ms;
use super::session::{ExecSessionManager, effective_timeout_ms};
use super::unified::UnifiedExecTool;
use super::{ExecCommandTool, MAX_REMOTE_COMMAND_TIMEOUT_MS, WriteStdinTool};
use crate::workspace::Workspace;

#[tokio::test]
async fn exec_command_returns_completed_output_without_session_polling() {
    let root = temp_workspace("roder-exec");
    std::fs::create_dir_all(&root).unwrap();
    let manager = Arc::new(ExecSessionManager::default());
    let tool = ExecCommandTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager,
        command_shell: test_command_shell(),
        backend: None,
    };
    let cmd = if cfg!(windows) {
        "[Console]::Out.Write('hi')"
    } else {
        "printf hi"
    };

    let result = tool
        .execute(
            context(&root),
            call(
                "exec_command",
                json!({ "cmd": cmd, "yield_time_ms": 1000, "login": false }),
            ),
        )
        .await
        .unwrap();

    assert!(!result.is_error);
    assert_eq!(result.data["status"], "completed");
    assert_eq!(result.data["aggregated_output"], "hi");

    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[tokio::test]
async fn exec_command_keeps_characters_split_across_reads() {
    let root = temp_workspace("roder-exec-utf8");
    std::fs::create_dir_all(&root).unwrap();
    let tool = ExecCommandTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager: Arc::new(ExecSessionManager::default()),
        command_shell: test_command_shell(),
        backend: None,
    };
    // The pauses put each half of the character in its own read.
    let cmd = r"printf 'caf\303'; sleep 0.2; printf '\251 \360\237'; sleep 0.2; printf '\230\200'";

    let result = tool
        .execute(
            context(&root),
            call(
                "exec_command",
                json!({ "cmd": cmd, "yield_time_ms": 1500, "login": false }),
            ),
        )
        .await
        .unwrap();
    let _ = std::fs::remove_dir_all(root);

    assert_eq!(result.data["status"], "completed");
    assert_eq!(result.data["aggregated_output"], "café 😀");
}

#[tokio::test]
async fn exec_command_does_not_snapshot_workspace_changes_as_hunks() {
    let root = temp_workspace("roder-exec-hunks");
    std::fs::create_dir_all(root.join("src/routes")).unwrap();
    std::fs::write(root.join("src/routes/index.tsx"), "old title\n").unwrap();
    let manager = Arc::new(ExecSessionManager::default());
    let tool = ExecCommandTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager,
        command_shell: roder_api::command_shell::default_command_shell(),
        backend: None,
    };

    let result = tool
        .execute(
            context(&root),
            call(
                "exec_command",
                json!({
                    "cmd": "node -e \"require('fs').writeFileSync('src/routes/index.tsx', 'new title\\n')\"",
                    "yield_time_ms": 100,
                    "login": false
                }),
            ),
        )
        .await
        .unwrap();

    assert!(result.data.get("hunks").is_none());

    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[tokio::test]
async fn write_stdin_polls_running_session() {
    let root = temp_workspace("roder-exec-stdin");
    std::fs::create_dir_all(&root).unwrap();
    let manager = Arc::new(ExecSessionManager::default());
    let exec = ExecCommandTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager: manager.clone(),
        command_shell: test_command_shell(),
        backend: None,
    };
    let stdin = WriteStdinTool {
        manager,
        backend: None,
    };
    let cmd = if cfg!(windows) {
        "[Console]::Out.Write('got:' + [Console]::In.ReadLine())"
    } else {
        "read line; printf got:$line"
    };

    let started = exec
        .execute(
            context(&root),
            call(
                "exec_command",
                json!({
                    "cmd": cmd,
                    "yield_time_ms": 10
                }),
            ),
        )
        .await
        .unwrap();
    assert_eq!(started.data["status"], "running");
    let session_id = started.data["session_id"].as_u64().unwrap();

    let polled = stdin
        .execute(
            context(&root),
            call(
                "write_stdin",
                json!({
                    "session_id": session_id,
                    "chars": "hello\n",
                    "yield_time_ms": 100
                }),
            ),
        )
        .await
        .unwrap();

    assert!(!polled.is_error);
    assert_eq!(polled.data["status"], "completed");
    assert_eq!(polled.data["aggregated_output"], "got:hello");

    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[tokio::test]
async fn exec_command_uses_context_command_shell_by_default() {
    let root = temp_workspace("roder-exec-context-shell");
    std::fs::create_dir_all(&root).unwrap();
    let shell = root.join("record-shell.sh");
    std::fs::write(
        &shell,
        "#!/bin/sh\nprintf '%s\\n' \"$0\" > used-shell.txt\nexec /bin/sh \"$@\"\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(&shell).unwrap().permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&shell, permissions).unwrap();
    let manager = Arc::new(ExecSessionManager::default());
    let tool = ExecCommandTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager,
        command_shell: "bash".to_string(),
        backend: None,
    };

    let result = tool
        .execute(
            context(&root).with_command_shell(shell.display().to_string()),
            call(
                "exec_command",
                json!({ "cmd": "printf hi", "yield_time_ms": 1500 }),
            ),
        )
        .await
        .unwrap();

    assert!(!result.is_error);
    assert_eq!(result.data["status"], "completed");
    assert_eq!(result.data["shell"], shell.display().to_string());
    assert_eq!(
        std::fs::read_to_string(root.join("used-shell.txt"))
            .unwrap()
            .trim(),
        shell.display().to_string()
    );

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn effective_timeout_reserves_deadline_finalization_window() {
    assert_eq!(effective_timeout_ms(None, None), None);
    assert_eq!(effective_timeout_ms(Some(5_000), None), Some(5_000));
    assert_eq!(effective_timeout_ms(None, Some(90)), Some(60_000));
    assert_eq!(effective_timeout_ms(Some(120_000), Some(90)), Some(60_000));
    assert_eq!(effective_timeout_ms(Some(5_000), Some(90)), Some(5_000));
    assert_eq!(effective_timeout_ms(None, Some(5)), Some(1_000));
}

#[test]
fn remote_timeout_is_always_finite_and_capped() {
    assert_eq!(
        normalized_remote_timeout_ms(None),
        Some(MAX_REMOTE_COMMAND_TIMEOUT_MS)
    );
    assert_eq!(normalized_remote_timeout_ms(Some(42_000)), Some(42_000));
    assert_eq!(
        normalized_remote_timeout_ms(Some(MAX_REMOTE_COMMAND_TIMEOUT_MS)),
        Some(MAX_REMOTE_COMMAND_TIMEOUT_MS)
    );
    assert_eq!(
        normalized_remote_timeout_ms(Some(12 * 60 * 60 * 1000)),
        Some(MAX_REMOTE_COMMAND_TIMEOUT_MS)
    );
}

#[tokio::test]
async fn exec_command_clamps_missing_timeout_to_deadline_remaining() {
    let root = temp_workspace("roder-exec-deadline");
    std::fs::create_dir_all(&root).unwrap();
    let manager = Arc::new(ExecSessionManager::default());
    let tool = ExecCommandTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager,
        command_shell: roder_api::command_shell::default_command_shell(),
        backend: None,
    };

    let result = tool
        .execute(
            context(&root).with_deadline_remaining_seconds(1),
            call(
                "exec_command",
                json!({ "cmd": sleep_command(2), "yield_time_ms": 1200, "login": false }),
            ),
        )
        .await
        .unwrap();

    assert!(result.is_error);
    assert_eq!(result.data["status"], "timed_out");
    assert_eq!(result.data["timed_out"], true);
    assert_eq!(result.data["effective_timeout_ms"], 1000);

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn unified_exec_starts_a_new_session_without_session_id() {
    let root = temp_workspace("roder-unified-exec-new");
    std::fs::create_dir_all(&root).unwrap();
    let manager = Arc::new(ExecSessionManager::default());
    let tool = UnifiedExecTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager,
        command_shell: test_command_shell(),
        backend: None,
    };
    let cmd = if cfg!(windows) {
        "[Console]::Out.Write('hi')"
    } else {
        "printf hi"
    };

    let result = tool
        .execute(
            context(&root),
            call("unified_exec", json!({ "input": cmd, "timeout_ms": 1000 })),
        )
        .await
        .unwrap();

    assert!(!result.is_error);
    assert_eq!(result.data["status"], "completed");
    assert_eq!(result.data["aggregated_output"], "hi");

    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[tokio::test]
async fn unified_exec_reuses_a_session_via_string_session_id() {
    let root = temp_workspace("roder-unified-exec-reuse");
    std::fs::create_dir_all(&root).unwrap();
    let manager = Arc::new(ExecSessionManager::default());
    let tool = UnifiedExecTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager,
        command_shell: test_command_shell(),
        backend: None,
    };

    let started = tool
        .execute(
            context(&root),
            call("unified_exec", json!({ "input": "cat", "timeout_ms": 200 })),
        )
        .await
        .unwrap();
    assert_eq!(started.data["status"], "running");
    // Codex's wire shape returns session_id as a string; the model is
    // expected to echo that same string back on the next call.
    let session_id = started.data["session_id"].as_str().unwrap().to_string();

    let echoed = tool
        .execute(
            context(&root),
            call(
                "unified_exec",
                json!({
                    "input": "hello\n",
                    "session_id": session_id,
                    "timeout_ms": 200
                }),
            ),
        )
        .await
        .unwrap();

    assert!(!echoed.is_error);
    assert_eq!(echoed.data["session_id"], json!(session_id));
    assert_eq!(echoed.data["aggregated_output"], "hello");

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn unified_exec_returns_running_session_id_when_timeout_elapses() {
    let root = temp_workspace("roder-unified-exec-timeout");
    std::fs::create_dir_all(&root).unwrap();
    let manager = Arc::new(ExecSessionManager::default());
    let tool = UnifiedExecTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager,
        command_shell: roder_api::command_shell::default_command_shell(),
        backend: None,
    };

    let result = tool
        .execute(
            context(&root),
            call(
                "unified_exec",
                json!({ "input": sleep_command(5), "timeout_ms": 200 }),
            ),
        )
        .await
        .unwrap();

    // The process is still running past timeout_ms: unified_exec only
    // bounds how long it waits for output, it does not kill the session.
    assert_eq!(result.data["status"], "running");
    assert!(result.data["session_id"].as_str().is_some());

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn unified_exec_reports_unknown_session_id() {
    let root = temp_workspace("roder-unified-exec-missing");
    std::fs::create_dir_all(&root).unwrap();
    let manager = Arc::new(ExecSessionManager::default());
    let tool = UnifiedExecTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager,
        command_shell: test_command_shell(),
        backend: None,
    };

    let result = tool
        .execute(
            context(&root),
            call(
                "unified_exec",
                // A string session_id (Codex's wire shape) must resolve the
                // same as an integer one.
                json!({ "input": "echo hi", "session_id": "9999" }),
            ),
        )
        .await
        .unwrap();

    assert!(result.is_error);
    assert_eq!(result.data["status"], "not_found");

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn unified_exec_rejects_non_numeric_session_id() {
    let root = temp_workspace("roder-unified-exec-bad-id");
    std::fs::create_dir_all(&root).unwrap();
    let manager = Arc::new(ExecSessionManager::default());
    let tool = UnifiedExecTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager,
        command_shell: test_command_shell(),
        backend: None,
    };

    let result = tool
        .execute(
            context(&root),
            call(
                "unified_exec",
                json!({ "input": "echo hi", "session_id": "not-a-number" }),
            ),
        )
        .await
        .unwrap();

    assert!(result.is_error);
    assert_eq!(result.data["status"], "invalid_session_id");

    let _ = std::fs::remove_dir_all(root);
}

fn test_command_shell() -> String {
    if cfg!(windows) {
        "powershell".to_string()
    } else {
        roder_api::command_shell::default_command_shell()
    }
}

pub(super) fn call(name: &str, arguments: serde_json::Value) -> ToolCall {
    ToolCall {
        id: format!("call-{name}"),
        name: name.to_string(),
        arguments,
        raw_arguments: "{}".to_string(),
        thread_id: "thread-exec".to_string(),
        turn_id: "turn-exec".to_string(),
    }
}

pub(super) fn context(workspace: &std::path::Path) -> ToolExecutionContext {
    ToolExecutionContext::new(
        ThreadId::from("thread-exec"),
        TurnId::from("turn-exec"),
        PolicyMode::Default,
    )
    .with_workspace_handle(Arc::new(LocalWorkspaceHandle::new(workspace)))
    .with_process_runner(Arc::new(LocalProcessRunnerHandle))
}

pub(super) fn temp_workspace(prefix: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("{prefix}-{nanos}"))
}

fn sleep_command(seconds: u64) -> String {
    if cfg!(windows) {
        format!("Start-Sleep -Seconds {seconds}")
    } else {
        format!("sleep {seconds}")
    }
}
