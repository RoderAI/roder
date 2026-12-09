/// Trims `output` to its last `max_bytes` bytes (on a char boundary) and
/// returns how many of the removed bytes had not been read yet, i.e. sat at or
/// after `cursor`.
pub(super) fn trim_output_buffer_to_max_bytes(
    output: &mut String,
    cursor: &mut usize,
    max_bytes: usize,
) -> usize {
    if output.len() <= max_bytes {
        return 0;
    }

    let keep_from = output.len() - max_bytes;
    let remove_to = next_char_boundary(output, keep_from);
    let unread_removed = remove_to.saturating_sub(*cursor);
    output.replace_range(..remove_to, "");
    *cursor = cursor.saturating_sub(remove_to).min(output.len());
    unread_removed
}

/// Command output cut down for the model, plus the whole captured output when
/// anything was cut.
pub(super) struct TruncatedOutput {
    /// The tail the model sees, led by an `[N bytes omitted]` line when cut.
    pub(super) visible: String,
    /// Everything captured, when `visible` is not all of it. Led by a line
    /// stating how many bytes the capture buffer itself dropped, if any.
    pub(super) full: Option<String>,
}

/// Keeps the last `max_output_tokens * 4` bytes of `output` for the model.
/// `dropped_bytes` counts output lost before `output` (the capture buffer keeps
/// only its most recent [`super::exec::MAX_BUFFER_BYTES`]); it is reported in
/// both the visible marker and the full text.
pub(super) fn truncate_output(
    output: &str,
    dropped_bytes: usize,
    max_output_tokens: Option<usize>,
    default_max_output_tokens: usize,
) -> TruncatedOutput {
    let max_bytes = max_output_tokens
        .unwrap_or(default_max_output_tokens)
        .saturating_mul(4);
    if output.len() <= max_bytes && dropped_bytes == 0 {
        return TruncatedOutput {
            visible: output.trim_end().to_string(),
            full: None,
        };
    }

    let keep_from = output.len().saturating_sub(max_bytes);
    let suffix_start = next_char_boundary(output, keep_from);
    let suffix = output[suffix_start..].trim_end();
    let omitted = dropped_bytes + suffix_start;
    let full = if dropped_bytes > 0 {
        format!(
            "[{dropped_bytes} bytes omitted: the capture buffer keeps the last {} bytes]\n{}",
            super::exec::MAX_BUFFER_BYTES,
            output.trim_end()
        )
    } else {
        output.trim_end().to_string()
    };
    TruncatedOutput {
        visible: format!("[{omitted} bytes omitted]\n{suffix}"),
        full: Some(full),
    }
}

pub(super) fn format_exec_output(
    exit_code: Option<i32>,
    status: &str,
    duration_ms: u64,
    session_id: Option<u64>,
    timeout_ms: Option<u64>,
    output: &str,
) -> String {
    let exit = exit_code
        .map(|code| code.to_string())
        .unwrap_or_else(|| "still running".to_string());
    let mut text = format!(
        "Exit code: {exit}\nStatus: {status}\nWall time: {:.3} seconds",
        duration_ms as f64 / 1000.0
    );
    if status == "running"
        && let Some(session_id) = session_id
    {
        text.push_str(&format!("\nSession id: {session_id}"));
    }
    if status == "timed_out"
        && let Some(timeout_ms) = timeout_ms
    {
        text.push_str(&format!(
            "\nTimeout: killed after {}",
            format_timeout_ms(timeout_ms)
        ));
    }
    text.push_str(&format!("\nOutput:\n{output}"));
    text
}

/// Renders a timeout in whole seconds when it is one, otherwise milliseconds.
fn format_timeout_ms(timeout_ms: u64) -> String {
    if timeout_ms.is_multiple_of(1000) {
        format!("{} s", timeout_ms / 1000)
    } else {
        format!("{timeout_ms} ms")
    }
}

fn next_char_boundary(text: &str, start: usize) -> usize {
    if start >= text.len() {
        return text.len();
    }

    let mut index = start;
    while index < text.len() && !text.is_char_boundary(index) {
        index += 1;
    }
    index
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncates_output_on_utf8_boundary() {
        let output = format!("{}{}", "a".repeat(20), "é".repeat(20));

        let truncated = truncate_output(&output, 0, Some(5), 6000);

        assert!(truncated.visible.starts_with("["));
        assert!(truncated.visible.contains("bytes omitted]\n"));
        assert!(truncated.visible.ends_with('é'));
        assert_eq!(truncated.full.as_deref(), Some(output.as_str()));
    }

    #[test]
    fn output_within_budget_has_no_full_copy() {
        let truncated = truncate_output("ok\n", 0, None, 6000);

        assert_eq!(truncated.visible, "ok");
        assert!(truncated.full.is_none());
    }

    #[test]
    fn buffer_drops_are_reported_even_within_budget() {
        let truncated = truncate_output("tail\n", 12, None, 6000);

        assert_eq!(truncated.visible, "[12 bytes omitted]\ntail");
        assert_eq!(
            truncated.full.as_deref(),
            Some("[12 bytes omitted: the capture buffer keeps the last 1048576 bytes]\ntail")
        );
    }

    #[test]
    fn visible_marker_counts_buffer_drops_and_tail_cut() {
        let truncated = truncate_output("0123456789", 100, Some(1), 6000);

        assert_eq!(truncated.visible, "[106 bytes omitted]\n6789");
        assert!(truncated.full.unwrap().ends_with("\n0123456789"));
    }

    #[test]
    fn timed_out_output_states_the_timeout() {
        let text = format_exec_output(Some(-1), "timed_out", 2000, None, Some(2000), "partial");
        assert_eq!(
            text,
            "Exit code: -1\nStatus: timed_out\nWall time: 2.000 seconds\nTimeout: killed after 2 s\nOutput:\npartial"
        );
        let text = format_exec_output(Some(-1), "timed_out", 1500, None, Some(1500), "");
        assert!(text.contains("Timeout: killed after 1500 ms"));
    }

    #[test]
    fn completed_output_omits_the_timeout() {
        let text = format_exec_output(Some(0), "completed", 10, None, Some(2000), "ok");
        assert!(!text.contains("Timeout"));
    }

    #[test]
    fn trims_output_buffer_on_utf8_boundary_and_updates_cursor() {
        let mut output = format!("{}{}", "é".repeat(8), "tail");
        let mut cursor = output.len();

        let unread = trim_output_buffer_to_max_bytes(&mut output, &mut cursor, 5);

        assert_eq!(output, "tail");
        assert_eq!(cursor, output.len());
        assert_eq!(unread, 0);
    }

    #[test]
    fn trimming_buffer_resets_cursor_when_unread_prefix_is_removed() {
        let mut output = format!("{}{}", "é".repeat(8), "tail");
        let mut cursor = 2;

        let unread = trim_output_buffer_to_max_bytes(&mut output, &mut cursor, 5);

        assert_eq!(output, "tail");
        assert_eq!(cursor, 0);
        assert_eq!(unread, 14);
    }
}
