//! When an exec result is cut to its tail for the model, the whole captured
//! output (up to the 1 MiB capture buffer) rides along under
//! `TOOL_RESULT_FULL_TEXT_KEY` so the runtime can spill all of it.

use std::sync::Arc;

use roder_api::tools::{TOOL_RESULT_FULL_TEXT_KEY, ToolExecutor, ToolResult};
use serde_json::json;

use super::ExecCommandTool;
use super::session::ExecSessionManager;
use super::tests::{call, context, temp_workspace};
use crate::workspace::Workspace;

async fn exec(prefix: &str, cmd: &str) -> ToolResult {
    let root = temp_workspace(prefix);
    std::fs::create_dir_all(&root).unwrap();
    let tool = ExecCommandTool {
        workspace: Workspace::new(root.clone()).unwrap(),
        manager: Arc::new(ExecSessionManager::default()),
        command_shell: "/bin/sh".to_string(),
        backend: None,
    };
    let result = tool
        .execute(
            context(&root),
            call(
                "exec_command",
                json!({ "cmd": cmd, "yield_time_ms": 30_000, "login": false }),
            ),
        )
        .await
        .unwrap();
    let _ = std::fs::remove_dir_all(root);
    result
}

fn full_text(result: &ToolResult) -> &str {
    result.data[TOOL_RESULT_FULL_TEXT_KEY]
        .as_str()
        .expect("truncated exec output carries the full text")
}

#[tokio::test]
async fn two_hundred_thousand_line_output_keeps_first_and_last_line_in_full_text() {
    // 200,000 lines, about 400 KB: under the 1 MiB capture buffer.
    let result = exec(
        "roder-exec-full-200k",
        "awk 'BEGIN { print \"line-first\"; for (i = 2; i < 200000; i++) print i % 10; print \"line-last\" }'",
    )
    .await;

    assert_eq!(result.data["status"], "completed");
    // The model-visible text is still the truncated tail.
    assert!(
        result.text.contains(" bytes omitted]\n"),
        "{}",
        &result.text[..200]
    );
    assert!(!result.text.contains("line-first"));
    assert!(result.text.ends_with("\nline-last"));

    let full = full_text(&result);
    assert!(full.starts_with("Exit code: 0\nStatus: completed\n"));
    assert!(full.contains("\nOutput:\nline-first\n2\n3\n"));
    assert!(full.ends_with("\n8\n9\nline-last"));
    assert_eq!(
        full.split_once("Output:\n").unwrap().1.lines().count(),
        200_000
    );
    assert!(!full.contains("bytes omitted"));
}

#[tokio::test]
async fn output_past_the_capture_buffer_states_the_dropped_bytes() {
    // `seq 1 200000` prints 1,288,895 bytes, more than the 1 MiB buffer keeps.
    let result = exec("roder-exec-full-ring", "seq 1 200000").await;

    let dropped = 1_288_895 - super::MAX_BUFFER_BYTES;
    let full = full_text(&result);
    assert!(
        full.contains(&format!(
            "\nOutput:\n[{dropped} bytes omitted: the capture buffer keeps the last 1048576 bytes]\n"
        )),
        "{}",
        &full[..300]
    );
    assert!(full.ends_with("\n199999\n200000"));
    let kept = full.split_once("bytes]\n").unwrap().1;
    assert_eq!(kept.len(), super::MAX_BUFFER_BYTES - 1); // trailing newline trimmed

    let visible_omitted = 1_288_895 - super::DEFAULT_MAX_OUTPUT_TOKENS * 4;
    assert!(
        result
            .text
            .contains(&format!("Output:\n[{visible_omitted} bytes omitted]\n")),
        "{}",
        &result.text[..200]
    );
    assert!(result.text.ends_with("\n200000"));
}

#[tokio::test]
async fn short_output_carries_no_full_text() {
    let result = exec("roder-exec-full-short", "echo hi").await;

    assert_eq!(result.text.lines().last(), Some("hi"));
    assert!(result.data.get(TOOL_RESULT_FULL_TEXT_KEY).is_none());
}
