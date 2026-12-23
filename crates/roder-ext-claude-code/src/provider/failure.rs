//! Turning the SDK's errors into messages for the transcript.

/// Precedes what the CLI last wrote to stderr, which can be up to 64 KiB.
const STDERR_HEADING: &str = "\nError output: ";
const MAX_STDERR_LINES: usize = 8;
const MAX_STDERR_CHARS: usize = 1000;

/// The error itself. Older warnings in stderr say nothing about its cause.
pub(super) fn cause(message: &str) -> &str {
    message
        .split_once(STDERR_HEADING)
        .map_or(message, |(cause, _)| cause)
}

pub(super) fn failure_message(message: &str) -> String {
    let Some((cause, stderr)) = message.split_once(STDERR_HEADING) else {
        return redact(message);
    };
    // Redact first, so cutting a token short cannot hide it.
    let stderr = redact(stderr);
    let lines = stderr.lines().collect::<Vec<_>>();
    let recent = lines[lines.len().saturating_sub(MAX_STDERR_LINES)..].join("\n");
    let skip = recent.chars().count().saturating_sub(MAX_STDERR_CHARS);
    let recent = recent.chars().skip(skip).collect::<String>();
    format!("{}{STDERR_HEADING}{recent}", redact(cause))
}

fn redact(message: &str) -> String {
    let mut redacted = message.to_string();
    for marker in ["ANTHROPIC_API_KEY", "CLAUDE_CODE"] {
        redacted = redacted.replace(marker, "[redacted]");
    }
    for prefix in ["Bearer ", "sk-ant-"] {
        redacted = redact_tokens(&redacted, prefix);
    }
    redacted
}

/// Replaces `prefix` and the token after it.
fn redact_tokens(text: &str, prefix: &str) -> String {
    let mut parts = text.split(prefix);
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let end = part
            .find(|ch: char| !ch.is_ascii_alphanumeric() && !"-_.~+/=".contains(ch))
            .unwrap_or(part.len());
        out.push_str("[redacted]");
        out.push_str(&part[end..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crash_keeps_only_the_latest_output() {
        let noise = (0..500).map(|n| format!("line {n}\n")).collect::<String>();
        let message = format!("Command failed (exit code: 3)\nError output: {noise}disk full");
        let shown = failure_message(&message);
        assert!(shown.starts_with("Command failed (exit code: 3)\nError output: line 493\n"));
        assert!(shown.ends_with("line 499\ndisk full"), "{shown}");
        assert_eq!(cause(&message), "Command failed (exit code: 3)");

        let long = format!("Failed\nError output: {}end", "é".repeat(5000));
        let shown = failure_message(&long);
        assert!(shown.chars().count() < 1100 && shown.ends_with("end"));
        assert_eq!(failure_message("API Error: 500"), "API Error: 500");
    }

    #[test]
    fn credentials_never_reach_the_transcript() {
        let shown = failure_message(
            "ANTHROPIC_API_KEY\nError output: Authorization: Bearer abc.def-1, key 'sk-ant-api03-xyz' bad",
        );
        assert_eq!(
            shown,
            "[redacted]\nError output: Authorization: [redacted], key '[redacted]' bad"
        );
    }
}
