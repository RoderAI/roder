use std::sync::Arc;
use std::time::Duration;

use roder_api::remote_runner::RemoteRunnerSession;
use roder_api::tools::{ToolExecutionContext, ToolExecutor};
use serde_json::json;

use super::remote::{RemoteExecOptions, run_remote_exec};
use super::session::ExecSessionManager;
use super::tests::{call, context, temp_workspace};
use super::{ExecCommandTool, MAX_REMOTE_COMMAND_TIMEOUT_MS, WriteStdinTool};
use crate::workspace::Workspace;

#[tokio::test]
async fn exec_command_routes_pwd_and_ls_to_remote_runner_workspace() {
    let root = temp_workspace("roder-exec-remote");
    std::fs::create_dir_all(&root).unwrap();
    let tool = ExecCommandTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager: Arc::new(ExecSessionManager::default()),
        command_shell: roder_api::command_shell::default_command_shell(),
        backend: None,
    };
    let state = Arc::new(crate::remote_test_support::RecordingRunnerState::default());
    let ctx =
        context(&root).with_remote_workspace(Arc::new(roder_api::remote_runner::RemoteWorkspace {
            session: Arc::new(crate::remote_test_support::RecordingRunnerSession {
                state: state.clone(),
            }),
            root: "/sandbox/workspace".into(),
            read_roots: Vec::new(),
        }));

    let result = tool
        .execute(
            ctx,
            call("exec_command", json!({ "cmd": "pwd; ls", "login": true })),
        )
        .await
        .unwrap();

    assert!(!result.is_error);
    assert_eq!(result.data["status"], "completed");
    assert_eq!(result.data["cwd"], "/sandbox/workspace");
    assert_eq!(result.data["session_id"], serde_json::Value::Null);
    let command = state.commands.lock().unwrap().first().cloned().unwrap();
    assert_eq!(command.program, "sh");
    assert_eq!(command.args, vec!["-lc", "pwd; ls"]);
    assert_eq!(
        command.cwd.as_deref(),
        Some(std::path::Path::new("/sandbox/workspace"))
    );

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn remote_exec_normalizes_a_multi_hour_turn_deadline_before_dispatch() {
    let root = temp_workspace("roder-exec-remote-long-turn");
    std::fs::create_dir_all(&root).unwrap();
    let tool = ExecCommandTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager: Arc::new(ExecSessionManager::default()),
        command_shell: roder_api::command_shell::default_command_shell(),
        backend: None,
    };
    let state = Arc::new(crate::remote_test_support::RecordingRunnerState::default());

    let result = tool
        .execute(
            remote_context(&root, state.clone()).with_deadline_remaining_seconds(12 * 60 * 60),
            call("exec_command", json!({ "cmd": "ls" })),
        )
        .await
        .unwrap();

    assert!(!result.is_error);
    assert_eq!(
        result.data["effective_timeout_ms"],
        MAX_REMOTE_COMMAND_TIMEOUT_MS
    );
    let command = state.commands.lock().unwrap().first().cloned().unwrap();
    assert_eq!(command.timeout_ms, Some(MAX_REMOTE_COMMAND_TIMEOUT_MS));

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn exec_command_remote_failure_never_falls_back_to_local_process() {
    let root = temp_workspace("roder-exec-remote-failure");
    std::fs::create_dir_all(&root).unwrap();
    let marker = root.join("must-not-exist");
    let tool = ExecCommandTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager: Arc::new(ExecSessionManager::default()),
        command_shell: roder_api::command_shell::default_command_shell(),
        backend: None,
    };
    let state = Arc::new(crate::remote_test_support::RecordingRunnerState::default());
    *state.command_error.lock().unwrap() = Some("runner transport failed".to_string());
    let ctx = remote_context(&root, state.clone());

    let result = tool
        .execute(
            ctx,
            call(
                "exec_command",
                json!({ "cmd": format!("touch {}", marker.display()) }),
            ),
        )
        .await
        .unwrap();

    assert!(result.is_error);
    assert_eq!(result.data["status"], "failed");
    assert!(result.text.contains("runner transport failed"));
    assert!(!marker.exists());
    assert_eq!(state.commands.lock().unwrap().len(), 1);
    assert!(state.cancelled_commands.lock().unwrap().is_empty());

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn exec_command_rejects_remote_tty_without_running_command() {
    let root = temp_workspace("roder-exec-remote-tty");
    std::fs::create_dir_all(&root).unwrap();
    let tool = ExecCommandTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager: Arc::new(ExecSessionManager::default()),
        command_shell: roder_api::command_shell::default_command_shell(),
        backend: None,
    };
    let state = Arc::new(crate::remote_test_support::RecordingRunnerState::default());

    let error = tool
        .execute(
            remote_context(&root, state.clone()),
            call("exec_command", json!({ "cmd": "bash", "tty": true })),
        )
        .await
        .unwrap_err();

    assert!(error.to_string().contains("tty sessions are not supported"));
    assert!(state.commands.lock().unwrap().is_empty());

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn write_stdin_rejects_remote_interactive_continuation() {
    let root = temp_workspace("roder-exec-remote-stdin");
    std::fs::create_dir_all(&root).unwrap();
    let tool = WriteStdinTool {
        manager: Arc::new(ExecSessionManager::default()),
        backend: None,
    };
    let state = Arc::new(crate::remote_test_support::RecordingRunnerState::default());

    let error = tool
        .execute(
            remote_context(&root, state.clone()),
            call("write_stdin", json!({ "session_id": 1, "chars": "hi" })),
        )
        .await
        .unwrap_err();

    assert!(
        error
            .to_string()
            .contains("remote exec_command calls are non-interactive")
    );
    assert!(state.commands.lock().unwrap().is_empty());

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn exec_command_remote_timeout_is_bounded_and_cancellable() {
    let root = temp_workspace("roder-exec-remote-timeout");
    std::fs::create_dir_all(&root).unwrap();
    let tool = ExecCommandTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager: Arc::new(ExecSessionManager::default()),
        command_shell: roder_api::command_shell::default_command_shell(),
        backend: None,
    };
    let state = Arc::new(crate::remote_test_support::RecordingRunnerState::default());
    state
        .command_delay_ms
        .store(50, std::sync::atomic::Ordering::SeqCst);

    let result = tool
        .execute(
            remote_context(&root, state.clone()),
            call(
                "exec_command",
                json!({ "cmd": "sleep 10", "timeout_ms": 1 }),
            ),
        )
        .await
        .unwrap();

    assert!(result.is_error);
    assert_eq!(result.data["status"], "timed_out");
    assert_eq!(result.data["effective_timeout_ms"], 1);
    assert_eq!(result.data["timed_out"], true);
    tokio::time::timeout(Duration::from_millis(100), async {
        while state.cancelled_commands.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("timed-out command should request remote cancellation");
    assert_eq!(
        state.cancelled_commands.lock().unwrap().as_slice(),
        ["call-exec_command"]
    );

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn exec_command_timeout_does_not_wait_for_stalled_remote_cancellation() {
    let root = temp_workspace("roder-exec-remote-stalled-cancel");
    std::fs::create_dir_all(&root).unwrap();
    let tool = ExecCommandTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager: Arc::new(ExecSessionManager::default()),
        command_shell: roder_api::command_shell::default_command_shell(),
        backend: None,
    };
    let state = Arc::new(crate::remote_test_support::RecordingRunnerState::default());
    state
        .command_delay_ms
        .store(50, std::sync::atomic::Ordering::SeqCst);
    state
        .cancel_never_resolves
        .store(true, std::sync::atomic::Ordering::SeqCst);

    let result = tokio::time::timeout(
        Duration::from_millis(250),
        tool.execute(
            remote_context(&root, state.clone()),
            call(
                "exec_command",
                json!({ "cmd": "sleep 10", "timeout_ms": 1 }),
            ),
        ),
    )
    .await
    .expect("stalled cancellation must not extend the command timeout")
    .unwrap();

    assert!(result.is_error);
    assert_eq!(result.data["status"], "timed_out");
    tokio::time::timeout(Duration::from_millis(100), async {
        while state.cancelled_commands.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("remote cancellation should still be attempted");

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn dropping_remote_exec_requests_cancellation() {
    let root = temp_workspace("roder-exec-remote-drop-cancel");
    std::fs::create_dir_all(&root).unwrap();
    let state = Arc::new(crate::remote_test_support::RecordingRunnerState::default());
    state
        .command_delay_ms
        .store(5_000, std::sync::atomic::Ordering::SeqCst);
    let session: Arc<dyn RemoteRunnerSession> =
        Arc::new(crate::remote_test_support::RecordingRunnerSession {
            state: state.clone(),
        });

    let task = tokio::spawn(run_remote_exec(
        session,
        RemoteExecOptions {
            command_id: "drop-exec-command".to_string(),
            command: "sleep 10".to_string(),
            cwd_path: root.clone(),
            cwd: root.display().to_string(),
            shell: "sh".to_string(),
            login: false,
            timeout_ms: None,
            max_output_tokens: None,
        },
    ));
    tokio::time::timeout(Duration::from_millis(100), async {
        while state.commands.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("remote command should start before interruption");

    task.abort();
    assert!(matches!(task.await, Err(error) if error.is_cancelled()));
    tokio::time::timeout(Duration::from_millis(100), async {
        while state.cancelled_commands.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("dropping the remote command should request cancellation");
    assert_eq!(
        state.cancelled_commands.lock().unwrap().as_slice(),
        ["drop-exec-command"]
    );

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn exec_command_remote_output_uses_exec_truncation_shape() {
    let root = temp_workspace("roder-exec-remote-truncation");
    std::fs::create_dir_all(&root).unwrap();
    let tool = ExecCommandTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager: Arc::new(ExecSessionManager::default()),
        command_shell: roder_api::command_shell::default_command_shell(),
        backend: None,
    };
    let state = Arc::new(crate::remote_test_support::RecordingRunnerState::default());
    *state.command_stdout.lock().unwrap() = Some("x".repeat(128));

    let result = tool
        .execute(
            remote_context(&root, state),
            call(
                "exec_command",
                json!({ "cmd": "big-output", "max_output_tokens": 2 }),
            ),
        )
        .await
        .unwrap();

    let output = result.data["aggregated_output"].as_str().unwrap();
    assert!(output.starts_with("[120 bytes omitted]\n"));
    assert!(output.ends_with("xxxxxxxx"));
    let full = result.data[roder_api::tools::TOOL_RESULT_FULL_TEXT_KEY]
        .as_str()
        .unwrap();
    assert!(
        full.ends_with(&format!("Output:\n{}", "x".repeat(128))),
        "{full}"
    );

    let _ = std::fs::remove_dir_all(root);
}

fn remote_context(
    workspace: &std::path::Path,
    state: Arc<crate::remote_test_support::RecordingRunnerState>,
) -> ToolExecutionContext {
    context(workspace).with_remote_workspace(Arc::new(roder_api::remote_runner::RemoteWorkspace {
        session: Arc::new(crate::remote_test_support::RecordingRunnerSession { state }),
        root: "/sandbox/workspace".into(),
        read_roots: Vec::new(),
    }))
}
