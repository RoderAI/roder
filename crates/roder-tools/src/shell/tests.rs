use std::sync::Arc;

use roder_api::events::{ThreadId, TurnId};
use roder_api::policy_mode::PolicyMode;
use roder_api::tools::{
    LocalProcessRunnerHandle, LocalWorkspaceHandle, ToolCall, ToolExecutionContext, ToolExecutor,
};
use serde_json::json;

use super::*;

#[tokio::test]
async fn shell_tool_returns_codex_style_aggregated_output() {
    let root = temp_workspace("roder-shell");
    std::fs::create_dir_all(&root).unwrap();
    let tool = ShellTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        command_shell: roder_api::command_shell::default_command_shell(),
        backend: None,
    };

    let command = success_command("hi");
    let result = tool
        .execute(context(&root), call(json!({ "command": command })))
        .await
        .unwrap();

    assert!(!result.is_error);
    assert!(result.text.contains("Exit code: 0"));
    assert!(result.text.contains("Output:\nhi"));
    assert_eq!(result.data["command"], command);
    assert_eq!(result.data["aggregated_output"], "hi");
    assert_eq!(result.data["status"], "completed");

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn shell_tool_does_not_snapshot_workspace_changes_as_hunks() {
    let root = temp_workspace("roder-shell-hunks");
    std::fs::create_dir_all(root.join("src/routes")).unwrap();
    std::fs::write(root.join("src/routes/index.tsx"), "old title\n").unwrap();
    let tool = ShellTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        command_shell: roder_api::command_shell::default_command_shell(),
        backend: None,
    };

    let result = tool
        .execute(
            context(&root),
            call(json!({
                "command": "node -e \"require('fs').writeFileSync('src/routes/index.tsx', 'new title\\n')\""
            })),
        )
        .await
        .unwrap();

    assert!(result.data.get("hunks").is_none());

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn shell_tool_marks_nonzero_exit_as_error() {
    let root = temp_workspace("roder-shell-fail");
    std::fs::create_dir_all(&root).unwrap();
    let tool = ShellTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        command_shell: roder_api::command_shell::default_command_shell(),
        backend: None,
    };

    let result = tool
        .execute(
            context(&root),
            call(json!({ "command": failure_command("nope", 7) })),
        )
        .await
        .unwrap();

    assert!(result.is_error);
    assert!(result.text.contains("Exit code: 7"));
    assert!(result.text.contains("nope"));
    assert_eq!(result.data["exit_code"], 7);
    assert_eq!(result.data["status"], "failed");

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn shell_tool_accepts_workspace_root_workdir_variants() {
    let root = temp_workspace("roder-shell-workdir");
    std::fs::create_dir_all(&root).unwrap();
    let tool = ShellTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        command_shell: roder_api::command_shell::default_command_shell(),
        backend: None,
    };

    for workdir in [".", "./", " . /", "'.'", "` . / `"] {
        let result = tool
            .execute(
                context(&root),
                call(json!({ "command": success_command("ok"), "workdir": workdir })),
            )
            .await
            .unwrap();
        assert!(!result.is_error, "workdir {workdir:?}: {}", result.text);
        assert_eq!(result.data["status"], "completed");
    }

    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[tokio::test]
async fn shell_tool_uses_context_command_shell() {
    let root = temp_workspace("roder-shell-context-shell");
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
    let tool = ShellTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        command_shell: "bash".to_string(),
        backend: None,
    };

    let result = tool
        .execute(
            context(&root).with_command_shell(shell.display().to_string()),
            call(json!({ "command": "printf ok" })),
        )
        .await
        .unwrap();

    assert!(!result.is_error);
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
    assert_eq!(effective_timeout_seconds(120, None), 120);
    assert_eq!(effective_timeout_seconds(120, Some(90)), 60);
    assert_eq!(effective_timeout_seconds(5, Some(90)), 5);
    assert_eq!(effective_timeout_seconds(120, Some(5)), 1);
}

#[tokio::test]
async fn shell_tool_clamps_timeout_to_deadline_remaining() {
    let root = temp_workspace("roder-shell-deadline");
    std::fs::create_dir_all(&root).unwrap();
    let tool = ShellTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        command_shell: roder_api::command_shell::default_command_shell(),
        backend: None,
    };

    let result = tool
        .execute(
            context(&root).with_deadline_remaining_seconds(1),
            call(json!({ "command": sleep_command(2) })),
        )
        .await
        .unwrap();

    assert!(result.is_error);
    assert_eq!(result.data["status"], "timed_out");
    assert_eq!(result.data["timed_out"], true);
    assert_eq!(result.data["effective_timeout_seconds"], 1);

    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[tokio::test]
async fn timed_out_shell_keeps_earlier_output_and_kills_descendants() {
    let root = temp_workspace("roder-shell-timeout-output");
    std::fs::create_dir_all(&root).unwrap();
    let tool = ShellTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        command_shell: "sh".to_string(),
        backend: None,
    };

    let result = tool
        .execute(
            context(&root),
            call(json!({
                "command": "echo merged; echo warned >&2; (sleep 2; touch survived) & wait",
                "timeout_seconds": 1
            })),
        )
        .await
        .unwrap();

    assert!(result.is_error);
    assert_eq!(result.data["timed_out"], true);
    assert!(
        result.text.ends_with(
            "command timed out after 1 seconds; output before the timeout:\nmerged\nwarned"
        ),
        "{}",
        result.text
    );
    tokio::time::sleep(std::time::Duration::from_millis(1_500)).await;
    assert!(!root.join("survived").exists());

    let _ = std::fs::remove_dir_all(root);
}

fn call(arguments: serde_json::Value) -> ToolCall {
    ToolCall {
        id: "call-shell".to_string(),
        name: "shell".to_string(),
        arguments,
        raw_arguments: "{}".to_string(),
        thread_id: "thread-shell".to_string(),
        turn_id: "turn-shell".to_string(),
    }
}

fn context(workspace: &std::path::Path) -> ToolExecutionContext {
    ToolExecutionContext::new(
        ThreadId::from("thread-shell"),
        TurnId::from("turn-shell"),
        PolicyMode::Default,
    )
    .with_workspace_handle(Arc::new(LocalWorkspaceHandle::new(workspace)))
    .with_process_runner(Arc::new(LocalProcessRunnerHandle))
}

#[tokio::test]
async fn shell_tool_routes_remote_commands_through_runner_session() {
    let root = temp_workspace("roder-shell-remote");
    std::fs::create_dir_all(&root).unwrap();
    let state = std::sync::Arc::new(crate::remote_test_support::RecordingRunnerState::default());
    let ctx =
        context(&root).with_remote_workspace(Arc::new(roder_api::remote_runner::RemoteWorkspace {
            session: Arc::new(crate::remote_test_support::RecordingRunnerSession {
                state: state.clone(),
            }),
            root: "/sandbox/workspace".into(),
            read_roots: Vec::new(),
        }));
    let tool = ShellTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        command_shell: roder_api::command_shell::default_command_shell(),
        backend: None,
    };

    let result = tool
        .execute(
            ctx,
            call(json!({ "command": "echo hi", "workdir": "apps/web" })),
        )
        .await
        .unwrap();

    assert!(!result.is_error);
    assert!(result.text.contains("remote ok"));
    let commands = state.commands.lock().unwrap();
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].program, "sh");
    assert_eq!(
        commands[0].args,
        vec!["-lc".to_string(), "echo hi".to_string()]
    );
    // cwd resolves against the runner workspace root, not the local cwd.
    assert_eq!(
        commands[0].cwd.as_deref(),
        Some(std::path::Path::new("/sandbox/workspace/apps/web"))
    );

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn dropping_remote_shell_requests_cancellation() {
    let root = temp_workspace("roder-shell-remote-drop-cancel");
    std::fs::create_dir_all(&root).unwrap();
    let state = std::sync::Arc::new(crate::remote_test_support::RecordingRunnerState::default());
    state
        .command_delay_ms
        .store(5_000, std::sync::atomic::Ordering::SeqCst);
    let ctx =
        context(&root).with_remote_workspace(Arc::new(roder_api::remote_runner::RemoteWorkspace {
            session: Arc::new(crate::remote_test_support::RecordingRunnerSession {
                state: state.clone(),
            }),
            root: "/sandbox/workspace".into(),
            read_roots: Vec::new(),
        }));
    let tool = ShellTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        command_shell: roder_api::command_shell::default_command_shell(),
        backend: None,
    };

    let task = tokio::spawn(async move {
        tool.execute(ctx, call(json!({ "command": "sleep 10" })))
            .await
    });
    tokio::time::timeout(std::time::Duration::from_millis(100), async {
        while state.commands.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("remote shell command should start before interruption");

    task.abort();
    assert!(matches!(task.await, Err(error) if error.is_cancelled()));
    tokio::time::timeout(std::time::Duration::from_millis(100), async {
        while state.cancelled_commands.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("dropping the remote shell should request cancellation");
    assert_eq!(
        state.cancelled_commands.lock().unwrap().as_slice(),
        ["call-shell"]
    );

    let _ = std::fs::remove_dir_all(root);
}

fn temp_workspace(prefix: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("{prefix}-{nanos}"))
}

fn success_command(output: &str) -> String {
    if cfg!(windows) {
        format!("[Console]::Out.Write('{output}')")
    } else {
        format!("printf {output}")
    }
}

fn failure_command(output: &str, exit_code: i32) -> String {
    if cfg!(windows) {
        format!("[Console]::Error.Write('{output}'); exit {exit_code}")
    } else {
        format!("echo {output} >&2; exit {exit_code}")
    }
}

fn sleep_command(seconds: u64) -> String {
    if cfg!(windows) {
        format!("Start-Sleep -Seconds {seconds}")
    } else {
        format!("sleep {seconds}")
    }
}
