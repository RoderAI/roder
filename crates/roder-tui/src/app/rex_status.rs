//! Rex Program Status Protocol (OSC 7501) and pane title (OSC 2).

use std::io::{self, IsTerminal, Stdout, Write};

use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};

use super::{TerminalProgress, WaitKind};

// Address only our record: clearing the root would remove every program's
// status in this pane. BEL is a documented terminator understood by Rex.
const CLEAR_STATUS: &str = "\x1b]7501;state=clear:id=roder\x07";
const CLEAR_TITLE: &str = "\x1b]2;\x07";
const MAX_TITLE_BYTES: usize = 160;
const MAX_TITLE_CHARS: usize = 56;

pub(super) struct RexStatus<W: Write = Stdout> {
    output: W,
    show_thread_title: bool,
    emitted: Option<(String, TerminalProgress)>,
    dirty: bool,
}

impl RexStatus {
    pub(super) fn detect() -> Option<Self> {
        let output = io::stdout();
        if std::env::var_os("REX_BLOCK").is_none_or(|id| id.is_empty())
            || std::env::var_os("TMUX").is_some()
            || !output.is_terminal()
        {
            return None;
        }
        let show_thread_title = std::env::var_os("RODER_REX_THREAD_TITLES").as_deref()
            != Some(std::ffi::OsStr::new("0"));
        Some(Self::new(output, show_thread_title))
    }
}

impl<W: Write> RexStatus<W> {
    fn new(output: W, show_thread_title: bool) -> Self {
        Self {
            output,
            show_thread_title,
            emitted: None,
            dirty: false,
        }
    }

    pub(super) fn report(
        &mut self,
        thread_title: Option<&str>,
        thread_id: &str,
        state: TerminalProgress,
    ) -> io::Result<()> {
        let title = if self.show_thread_title {
            thread_title
                .map(clean_title)
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| format!("Thread {}", clean_title(thread_id)))
        } else {
            "Roder".into()
        };
        let title_changed = self.emitted.as_ref().is_none_or(|(old, _)| *old != title);
        if !title_changed && self.emitted.as_ref().is_some_and(|(_, old)| *old == state) {
            return Ok(());
        }

        self.dirty = true;
        if title_changed {
            let pane_title = if self.show_thread_title {
                format!("Roder: {title}")
            } else {
                title.clone()
            };
            write!(self.output, "\x1b]2;{pane_title}\x07")?;
        }
        let (state_key, kind, message) = match state {
            TerminalProgress::Idle => ("idle", "", "Ready"),
            TerminalProgress::Working => ("working", "", "Working on a turn"),
            TerminalProgress::Paused(WaitKind::Permission) => {
                ("blocked", ":kind=permission", "Tool approval required")
            }
            TerminalProgress::Paused(WaitKind::Question) => {
                ("blocked", ":kind=question", "Waiting for your answer")
            }
            TerminalProgress::Done => ("done", "", "Turn finished"),
            TerminalProgress::Error => ("error", "", "Turn failed"),
        };
        write!(
            self.output,
            "\x1b]7501;state={state_key}:id=roder:app=roder{kind}:title={}:msg={}\x07",
            STANDARD_NO_PAD.encode(&title),
            STANDARD_NO_PAD.encode(message),
        )?;
        self.output.flush()?;
        self.emitted = Some((title, state));
        Ok(())
    }

    pub(super) fn clear(&mut self) -> io::Result<()> {
        if self.dirty {
            write!(self.output, "{CLEAR_STATUS}{CLEAR_TITLE}")?;
            self.output.flush()?;
            self.emitted = None;
            self.dirty = false;
        }
        Ok(())
    }
}

impl<W: Write> Drop for RexStatus<W> {
    fn drop(&mut self) {
        let _ = self.clear();
    }
}

fn clean_title(text: &str) -> String {
    let first_line = text
        .trim()
        .split(['\n', '\r', '\u{0085}', '\u{2028}', '\u{2029}'])
        .next()
        .unwrap_or_default();
    let mut title = first_line
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(MAX_TITLE_CHARS + 1)
        .collect::<String>();
    if title.len() > MAX_TITLE_BYTES || title.chars().count() > MAX_TITLE_CHARS {
        let byte_limit = title.floor_char_boundary(MAX_TITLE_BYTES - 3);
        let char_limit = title
            .char_indices()
            .nth(MAX_TITLE_CHARS - 3)
            .map_or(title.len(), |(offset, _)| offset);
        title.truncate(byte_limit.min(char_limit));
        title.truncate(title.trim_end().len());
        title.push_str("...");
    }
    title.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_pane_title_and_activity_without_repeating_unchanged_reports() {
        let mut status = RexStatus::new(Vec::new(), true);
        status
            .report(None, "12345678", TerminalProgress::Idle)
            .unwrap();
        assert!(
            status
                .output
                .starts_with(b"\x1b]2;Roder: Thread 12345678\x07")
        );

        status.output.clear();
        status
            .report(None, "12345678", TerminalProgress::Idle)
            .unwrap();
        assert!(status.output.is_empty());

        status
            .report(Some("Fix tabs"), "12345678", TerminalProgress::Working)
            .unwrap();
        let output = std::str::from_utf8(&status.output).unwrap();
        assert!(output.starts_with("\x1b]2;Roder: Fix tabs\x07"));
        assert!(output.contains("state=working:id=roder:app=roder:title=Rml4IHRhYnM:"));

        for (state, expected) in [
            (
                TerminalProgress::Paused(WaitKind::Permission),
                "state=blocked:id=roder:app=roder:kind=permission:",
            ),
            (
                TerminalProgress::Paused(WaitKind::Question),
                "state=blocked:id=roder:app=roder:kind=question:",
            ),
            (TerminalProgress::Working, "state=working:"),
            (TerminalProgress::Done, "state=done:"),
            (TerminalProgress::Error, "state=error:"),
            (TerminalProgress::Idle, "state=idle:"),
        ] {
            status.output.clear();
            status.report(Some("Fix tabs"), "12345678", state).unwrap();
            assert!(
                std::str::from_utf8(&status.output)
                    .unwrap()
                    .starts_with(&format!("\x1b]7501;{expected}"))
            );
        }
    }

    #[test]
    fn title_is_one_safe_line_with_a_utf8_byte_limit() {
        assert_eq!(
            clean_title(" \x1b\x07Fix\u{202e}\u{009c} tabs\r\nSecret "),
            "Fix tabs"
        );
        assert_eq!(clean_title("Long\u{2028}don't publish this line"), "Long");
        let title = clean_title(&"🦖".repeat(80));
        assert!(title.ends_with("..."));
        assert!(title.len() <= MAX_TITLE_BYTES);
        assert!(title.chars().count() <= MAX_TITLE_CHARS);
    }

    #[test]
    fn private_titles_omit_thread_text_and_cleanup_only_owned_status() {
        let mut output = Vec::new();
        {
            let mut status = RexStatus::new(&mut output, false);
            status
                .report(Some("Sensitive"), "12345678", TerminalProgress::Working)
                .unwrap();
        }
        let output = String::from_utf8(output).unwrap();
        assert!(output.starts_with("\x1b]2;Roder\x07"));
        assert!(output.contains("title=Um9kZXI:"));
        assert!(!output.contains("Sensitive"));
        assert!(!output.contains("12345678"));
        assert!(output.ends_with("\x1b]7501;state=clear:id=roder\x07\x1b]2;\x07"));
    }
}
