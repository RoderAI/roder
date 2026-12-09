const MAX_TOOL_OUTPUT_LINES: usize = 200;
/// Lines kept from the start of an over-long output. The rest of the line
/// budget goes to the tail, where build and test failures usually land.
const HEAD_TOOL_OUTPUT_LINES: usize = 80;
const TAIL_TOOL_OUTPUT_LINES: usize = MAX_TOOL_OUTPUT_LINES - HEAD_TOOL_OUTPUT_LINES;
const MAX_TOOL_OUTPUT_CHARS: usize = 20_000;
/// The full output of a spilled result is on disk, so the inline excerpt only
/// needs to orient the model. It is re-sent every round, so keep it small and
/// biased towards the tail.
const ARTIFACT_EXCERPT_HEAD_CHARS: usize = 700;
const ARTIFACT_EXCERPT_TAIL_CHARS: usize = 2_000;

pub(crate) fn cap_tool_output_lines(output: String) -> String {
    let original_line_count = output.lines().count();
    let line_capped = cap_tool_output_line_count(output);
    cap_tool_output_chars(line_capped, original_line_count)
}

pub(crate) fn should_spill_tool_output(output: &str) -> bool {
    output.lines().count() > MAX_TOOL_OUTPUT_LINES || output.chars().count() > MAX_TOOL_OUTPUT_CHARS
}

/// `output` is what the artifact stores. `visible` is the text the tool meant
/// the model to see: the same as `output` unless the tool already cut it (an
/// exec result's tail). A cut that already fits the excerpt budget (a small
/// explicit `max_output_tokens`) is kept as the excerpt, so the model never
/// sees more than it asked for; otherwise the excerpt comes from `output`.
pub(crate) fn artifact_backed_tool_output(
    output: &str,
    visible: &str,
    artifact_reference: &str,
    label: &str,
) -> String {
    let line_count = output.lines().count();
    let byte_count = output.len();
    let excerpt_budget = ARTIFACT_EXCERPT_HEAD_CHARS + ARTIFACT_EXCERPT_TAIL_CHARS;
    let snippet = if visible.chars().count() <= excerpt_budget {
        visible.to_string()
    } else {
        artifact_excerpt(output)
    };
    format!(
        "Tool output was stored in a local context artifact because it exceeded inline limits.\n\
         Label: {label}\n\
         Total output lines: {line_count}\n\
         Total output bytes: {byte_count}\n\n\
         {artifact_reference}\n\n\
         Inline excerpt:\n{snippet}"
    )
}

/// Head and tail of a spilled output, cut at line boundaries when a line break
/// falls in the outer half of each budget. Long lines are cut mid-line instead,
/// so a single long line (or one ending in a newline) still shows its tail.
fn artifact_excerpt(text: &str) -> String {
    let total_chars = text.chars().count();
    if total_chars <= ARTIFACT_EXCERPT_HEAD_CHARS + ARTIFACT_EXCERPT_TAIL_CHARS {
        return text.to_string();
    }

    let head_end = byte_offset_of_char(text, ARTIFACT_EXCERPT_HEAD_CHARS);
    let head_end = text[..head_end]
        .rfind('\n')
        .map(|newline| newline + 1)
        .filter(|&cut| text[cut..head_end].chars().count() <= ARTIFACT_EXCERPT_HEAD_CHARS / 2)
        .unwrap_or(head_end);
    let tail_start = byte_offset_of_char(text, total_chars - ARTIFACT_EXCERPT_TAIL_CHARS);
    let tail_start = text[tail_start..]
        .find('\n')
        .map(|newline| tail_start + newline + 1)
        .filter(|&cut| text[tail_start..cut].chars().count() <= ARTIFACT_EXCERPT_TAIL_CHARS / 2)
        .unwrap_or(tail_start);
    if tail_start <= head_end {
        return text.to_string();
    }

    let head = &text[..head_end];
    let tail = &text[tail_start..];
    let omitted = text[head_end..tail_start].chars().count();
    let separator = if head.ends_with('\n') { "" } else { "\n" };
    format!("{head}{separator}{}\n{tail}", chars_omitted_marker(omitted))
}

fn byte_offset_of_char(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map_or(text.len(), |(offset, _)| offset)
}

fn cap_tool_output_line_count(output: String) -> String {
    let total = output.lines().count();
    if total <= MAX_TOOL_OUTPUT_LINES {
        return output;
    }

    let first_omitted = HEAD_TOOL_OUTPUT_LINES + 1;
    let last_omitted = total - TAIL_TOOL_OUTPUT_LINES;
    let mut kept = Vec::with_capacity(MAX_TOOL_OUTPUT_LINES + 1);
    kept.extend(output.lines().take(HEAD_TOOL_OUTPUT_LINES));
    let marker = format!(
        "[tool output truncated: {total} lines total; lines {first_omitted}-{last_omitted} omitted]"
    );
    kept.push(&marker);
    kept.extend(output.lines().skip(last_omitted));
    kept.join("\n")
}

fn cap_tool_output_chars(output: String, original_line_count: usize) -> String {
    if output.chars().count() <= MAX_TOOL_OUTPUT_CHARS {
        return output;
    }

    let prefix = format!("Total output lines: {original_line_count}\n\n");
    let content_budget = MAX_TOOL_OUTPUT_CHARS.saturating_sub(prefix.chars().count());
    format!("{prefix}{}", truncate_middle_chars(&output, content_budget))
}

fn chars_omitted_marker(omitted: usize) -> String {
    format!("[tool output truncated: {omitted} chars omitted]")
}

fn truncate_middle_chars(text: &str, max_chars: usize) -> String {
    let total_chars = text.chars().count();
    if total_chars <= max_chars {
        return text.to_string();
    }

    // Size the marker for the widest possible count so the real one, which
    // reports exactly the omitted span, still fits the budget.
    let widest_marker_chars = chars_omitted_marker(total_chars).chars().count() + 2;
    if widest_marker_chars >= max_chars {
        let marker = format!("\n{}\n", chars_omitted_marker(total_chars));
        return marker.chars().take(max_chars).collect();
    }

    let remaining = max_chars - widest_marker_chars;
    let marker = format!("\n{}\n", chars_omitted_marker(total_chars - remaining));
    let head_chars = remaining / 2;
    let tail_chars = remaining - head_chars;
    let head = text.chars().take(head_chars).collect::<String>();
    let tail = text
        .chars()
        .rev()
        .take(tail_chars)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<String>();

    format!("{head}{marker}{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const REFERENCE: &str = "[artifact: tool_output stdout lines=1 bytes=40008 id=artifact-1]";

    fn numbered_lines(count: usize) -> String {
        (1..=count)
            .map(|line| format!("line {line}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn inline_excerpt(summary: &str) -> &str {
        summary
            .split_once("Inline excerpt:\n")
            .expect("summary has an excerpt section")
            .1
    }

    #[test]
    fn caps_tool_output_lines_keeping_head_and_tail() {
        let capped = cap_tool_output_lines(numbered_lines(1_022));

        assert_eq!(capped.lines().count(), MAX_TOOL_OUTPUT_LINES + 1);
        assert!(capped.starts_with("line 1\n"));
        assert!(capped.contains("\nline 80\n"));
        assert!(!capped.contains("\nline 81\n"));
        assert!(capped.contains(
            "\n[tool output truncated: 1022 lines total; lines 81-902 omitted]\nline 903\n"
        ));
        assert!(capped.ends_with("\nline 1022"));
    }

    #[test]
    fn line_cap_keeps_trailing_error() {
        let mut output = numbered_lines(204);
        output.push_str("\nerror: boom");

        let capped = cap_tool_output_lines(output);

        assert_eq!(capped.lines().count(), MAX_TOOL_OUTPUT_LINES + 1);
        assert!(capped.contains("lines 81-85 omitted"));
        assert!(capped.ends_with("error: boom"));
    }

    #[test]
    fn leaves_output_at_line_limit_unchanged() {
        let output = numbered_lines(MAX_TOOL_OUTPUT_LINES);

        assert_eq!(cap_tool_output_lines(output.clone()), output);
    }

    #[test]
    fn caps_single_huge_line_by_char_budget_with_notice() {
        let output = format!("start{}end", "x".repeat(MAX_TOOL_OUTPUT_CHARS * 2));

        let capped = cap_tool_output_lines(output);

        assert!(capped.chars().count() <= MAX_TOOL_OUTPUT_CHARS);
        assert!(capped.starts_with("Total output lines: 1\n\nstart"));
        assert!(capped.ends_with("end"));
        let marker = "[tool output truncated: 20077 chars omitted]";
        assert!(capped.contains(marker));
        let kept = capped.chars().count() - "Total output lines: 1\n\n".len() - marker.len() - 2;
        assert_eq!(kept + 20_077, 40_008);
    }

    #[test]
    fn caps_multi_line_output_by_char_budget_even_under_line_limit() {
        let output = (1..=50)
            .map(|line| format!("line {line}: {}", "x".repeat(1_000)))
            .collect::<Vec<_>>()
            .join("\n");

        let capped = cap_tool_output_lines(output);

        assert!(capped.chars().count() <= MAX_TOOL_OUTPUT_CHARS);
        assert!(capped.starts_with("Total output lines: 50\n\nline 1:"));
        assert!(capped.contains("chars omitted"));
    }

    #[test]
    fn leaves_empty_tool_output_unchanged() {
        let capped = cap_tool_output_lines(String::new());

        assert_eq!(capped, "");
    }

    #[test]
    fn artifact_backed_summary_stays_bounded_and_names_reference() {
        let output = format!("start{}end", "x".repeat(MAX_TOOL_OUTPUT_CHARS * 2));
        let summary = artifact_backed_tool_output(&output, &output, REFERENCE, "stdout");

        assert!(should_spill_tool_output(&output));
        assert!(summary.contains("artifact-1"));
        assert!(summary.contains("Total output bytes: 40008"));
        let excerpt = inline_excerpt(&summary);
        assert!(excerpt.chars().count() <= 2_800);
        assert!(excerpt.starts_with("start"));
        assert!(excerpt.contains("[tool output truncated: 37308 chars omitted]"));
        assert!(excerpt.ends_with("end"));
    }

    #[test]
    fn artifact_excerpt_of_large_output_is_small_and_keeps_last_line() {
        let mut output = String::new();
        let mut line = 0;
        while output.len() < 1_000_000 {
            line += 1;
            output.push_str(&format!("progress line {line}\n"));
        }
        output.push_str("error[E0425]: cannot find value `boom`");

        let summary = artifact_backed_tool_output(&output, &output, REFERENCE, "stdout");
        let excerpt = inline_excerpt(&summary);

        assert!(excerpt.chars().count() <= 2_800, "{}", excerpt.len());
        assert!(excerpt.starts_with("progress line 1\n"));
        assert!(excerpt.ends_with("\nerror[E0425]: cannot find value `boom`"));
        let marker = excerpt
            .lines()
            .find(|line| line.starts_with("[tool output truncated:"))
            .expect("excerpt reports the omitted span");
        let omitted = marker
            .trim_start_matches("[tool output truncated: ")
            .trim_end_matches(" chars omitted]")
            .parse::<usize>()
            .unwrap();
        let kept = excerpt.chars().count() - marker.chars().count() - 1;
        assert_eq!(kept + omitted, output.chars().count());
        // Cuts land on line boundaries.
        assert!(
            excerpt
                .lines()
                .all(|line| line.starts_with("progress line ")
                    || line.starts_with("[tool output truncated:")
                    || line.starts_with("error["))
        );
    }

    #[test]
    fn artifact_excerpt_of_long_lines_keeps_head_and_tail_text() {
        // Minified output: a short first line, then one long line ending in a
        // newline. Snapping to those line breaks would empty the excerpt.
        let output = format!("ok\n{}tail-marker\n", "x".repeat(100_000));
        let summary = artifact_backed_tool_output(&output, &output, REFERENCE, "stdout");
        let excerpt = inline_excerpt(&summary);

        assert!(excerpt.chars().count() <= 2_800);
        assert!(excerpt.starts_with(&format!("ok\n{}", "x".repeat(600))));
        assert!(excerpt.ends_with(&format!("{}tail-marker\n", "x".repeat(1_900))));
    }

    #[test]
    fn artifact_excerpt_keeps_short_output_whole() {
        let output = numbered_lines(201);
        let summary = artifact_backed_tool_output(&output, &output, REFERENCE, "stdout");

        assert_eq!(inline_excerpt(&summary), output);
    }

    #[test]
    fn artifact_excerpt_excerpts_the_full_output_of_a_cut_result() {
        let full = numbered_lines(20_000);
        let tail_start = full.len() - 24_000;
        let visible = format!("[{tail_start} bytes omitted]\n{}", &full[tail_start..]);
        let summary = artifact_backed_tool_output(&full, &visible, REFERENCE, "stdout");

        assert!(summary.contains("Total output lines: 20000"));
        let excerpt = inline_excerpt(&summary);
        assert!(excerpt.chars().count() <= 2_800);
        assert!(excerpt.starts_with("line 1\n"));
        assert!(excerpt.ends_with("line 20000"));
    }

    #[test]
    fn artifact_excerpt_keeps_a_cut_that_already_fits_the_budget() {
        // A small explicit `max_output_tokens`: the model asked for this tail
        // only, so the excerpt is not widened to the full output's head.
        let full = numbered_lines(5_000);
        let tail_start = full.len() - 400;
        let visible = format!("[{tail_start} bytes omitted]\n{}", &full[tail_start..]);
        let summary = artifact_backed_tool_output(&full, &visible, REFERENCE, "stdout");

        assert!(summary.contains("Total output lines: 5000"));
        assert_eq!(inline_excerpt(&summary), visible);
    }

    #[test]
    fn notices_report_facts_without_advice() {
        let long_lines = cap_tool_output_lines(numbered_lines(500));
        let long_chars = cap_tool_output_lines("x".repeat(MAX_TOOL_OUTPUT_CHARS * 2));
        let output = "y\n".repeat(50_000);
        let spilled = artifact_backed_tool_output(&output, &output, REFERENCE, "stdout");

        for text in [long_lines, long_chars, spilled] {
            let lower = text.to_lowercase();
            assert!(!lower.contains("rerun"), "{text}");
            assert!(!lower.contains("narrower"), "{text}");
        }
    }
}
