//! The shell tool returns on process exit, keeps partial output on timeout,
//! and states timeout state in the model-visible text.

use roder_api::tools::ToolExecutor;
use serde_json::json;

use super::tests::{call, context, temp_workspace};
use super::*;

#[test]
fn timeout_line_reports_only_timeouts_and_changed_limits() {
    assert_eq!(timeout_line(None, 120, 120, false), None);
    assert_eq!(timeout_line(Some(30), 30, 30, false), None);
    assert_eq!(
        timeout_line(Some(2), 2, 2, true).as_deref(),
        Some("killed after 2 s (requested 2 s)")
    );
    assert_eq!(
        timeout_line(Some(86_400), 600, 600, false).as_deref(),
        Some("600 s (requested 86400 s; max 600 s)")
    );
    assert_eq!(
        timeout_line(Some(0), 1, 1, false).as_deref(),
        Some("1 s (requested 0 s; min 1 s)")
    );
    assert_eq!(
        timeout_line(None, 120, 45, false).as_deref(),
        Some("45 s (default 120 s; limited by turn deadline)")
    );
}

#[tokio::test]
async fn shell_timeout_keeps_partial_output_and_reports_the_timeout() {
    let root = temp_workspace("roder-shell-partial");
    std::fs::create_dir_all(&root).unwrap();
    let tool = unix_tool(&root);

    let started = std::time::Instant::now();
    let result = tool
        .execute(
            context(&root),
            call(json!({ "command": "echo a; sleep 30", "timeout_seconds": 1 })),
        )
        .await
        .unwrap();

    assert!(started.elapsed() < std::time::Duration::from_secs(3));
    assert!(result.is_error);
    assert_eq!(result.data["status"], "timed_out");
    assert_eq!(result.data["aggregated_output"], "a");
    assert_eq!(result.data["exit_code"], -1);
    assert!(
        result
            .text
            .contains("Timeout: killed after 1 s (requested 1 s)\nOutput:\na"),
        "{}",
        result.text
    );

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn shell_returns_on_exit_while_a_background_job_holds_stdout() {
    let root = temp_workspace("roder-shell-bg");
    std::fs::create_dir_all(&root).unwrap();
    let tool = unix_tool(&root);

    let started = std::time::Instant::now();
    let result = tool
        .execute(
            context(&root),
            call(json!({
                "command": "sleep 30 & echo bgpid=$!; echo started",
                "timeout_seconds": 10
            })),
        )
        .await
        .unwrap();

    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    assert!(!result.is_error, "{}", result.text);
    assert_eq!(result.data["status"], "completed");
    assert!(result.text.contains("started"));
    let pid = result
        .text
        .lines()
        .find_map(|line| line.strip_prefix("bgpid="))
        .expect("background pid")
        .trim()
        .to_string();
    let alive = process_alive(&pid);
    let _ = std::process::Command::new("kill").arg(&pid).status();
    assert!(alive, "a completed command's background job must survive");

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn shell_states_a_clamped_timeout_in_the_text() {
    let root = temp_workspace("roder-shell-clamp");
    std::fs::create_dir_all(&root).unwrap();
    let tool = unix_tool(&root);

    let result = tool
        .execute(
            context(&root),
            call(json!({ "command": "true", "timeout_seconds": 86_400 })),
        )
        .await
        .unwrap();

    assert!(!result.is_error);
    assert_eq!(result.data["effective_timeout_seconds"], 600);
    assert!(
        result
            .text
            .contains("Timeout: 600 s (requested 86400 s; max 600 s)"),
        "{}",
        result.text
    );

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn completed_shell_text_keeps_its_shape() {
    let root = temp_workspace("roder-shell-shape");
    std::fs::create_dir_all(&root).unwrap();
    let tool = unix_tool(&root);

    let result = tool
        .execute(
            context(&root),
            call(json!({ "command": "echo err >&2; echo out" })),
        )
        .await
        .unwrap();

    // stdout then stderr, no timeout line: identical to the previous format.
    let (head, output) = result.text.split_once("\nOutput:\n").unwrap();
    assert_eq!(output, "out\nerr");
    let lines: Vec<&str> = head.lines().collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0], "Exit code: 0");
    assert!(lines[1].starts_with("Wall time: ") && lines[1].ends_with(" seconds"));

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn shell_keeps_the_last_mebibyte_of_a_long_stream() {
    let root = temp_workspace("roder-shell-cap");
    std::fs::create_dir_all(&root).unwrap();
    let tool = unix_tool(&root);

    let result = tool
        .execute(
            context(&root),
            call(json!({
                "command": "head -c 3000000 /dev/zero | tr '\\0' a; printf END"
            })),
        )
        .await
        .unwrap();

    assert_eq!(result.data["status"], "completed");
    let output = result.data["aggregated_output"].as_str().unwrap();
    assert_eq!(output.len(), 1024 * 1024);
    assert!(output.ends_with("aaaEND"));

    let _ = std::fs::remove_dir_all(root);
}

fn unix_tool(root: &std::path::Path) -> ShellTool {
    ShellTool {
        workspace: Workspace::new(root.to_path_buf()).unwrap(),
        command_shell: "/bin/sh".to_string(),
        backend: None,
    }
}

fn process_alive(pid: &str) -> bool {
    let output = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", pid])
        .output()
        .unwrap();
    let state = String::from_utf8_lossy(&output.stdout);
    let state = state.trim();
    !state.is_empty() && !state.starts_with('Z')
}
