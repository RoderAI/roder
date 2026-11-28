use std::time::Duration;

use anyhow::ensure;
use roder_api::backend::BackendTerminalFrame;

use crate::pane::Pane;

pub(super) fn trust_selection(frame: &BackendTerminalFrame) -> Option<bool> {
    if !frame
        .lines
        .iter()
        .any(|line| line.contains("Yes, I trust this folder"))
    {
        return None;
    }
    frame.lines.iter().find_map(|line| {
        let selected = line.trim().strip_prefix('❯')?.trim();
        if selected.starts_with("Yes, I trust this folder") {
            Some(true)
        } else if selected.starts_with("No, exit") {
            Some(false)
        } else {
            None
        }
    })
}

pub(super) struct Composer {
    pub(super) ready: bool,
    pub(super) empty: bool,
    pub(super) busy: bool,
    pub(super) caption: Option<String>,
}

impl Composer {
    pub(super) fn from_frame(frame: &BackendTerminalFrame) -> Self {
        let border = |line: &str| line.starts_with("────");
        let composer = frame
            .lines
            .windows(3)
            .rposition(|lines| border(&lines[0]) && lines[1].starts_with('❯') && border(&lines[2]));
        let busy = composer.is_some_and(|row| {
            frame
                .lines
                .iter()
                .skip(row + 3)
                .take(4)
                .any(|line| line.contains("esc to interrupt"))
        });
        let empty = composer.is_some_and(|row| frame.lines[row + 1].trim() == "❯");
        let caption = if busy {
            composer.and_then(|row| {
                frame.lines[..row]
                    .iter()
                    .rev()
                    .take(8)
                    .find_map(|line| spinner_caption(line))
            })
        } else {
            None
        };
        Self {
            caption,
            ready: !frame.closed && composer.is_some() && !busy,
            empty,
            busy,
        }
    }
}

fn spinner_caption(line: &str) -> Option<String> {
    let line = line.trim_start();
    let glyph = line.chars().next()?;
    if !"✢✳✽✻✶✷✹✸✵✦✧·*".contains(glyph) {
        return None;
    }
    let label = line[glyph.len_utf8()..].strip_prefix(' ')?;
    let end = label
        .find('…')
        .map(|at| at + '…'.len_utf8())
        .or_else(|| label.find("...").map(|at| at + 3))?;
    let caption = label[..end].trim();
    (caption.len() <= 160 && caption.chars().any(char::is_alphabetic)).then(|| caption.to_owned())
}

pub(super) async fn trust(pane: &mut Pane, approved: bool) -> anyhow::Result<()> {
    ensure!(
        trust_selection(&pane.frame()?).is_some(),
        "Claude Code's workspace trust prompt is no longer open"
    );
    if !approved {
        return pane.key("Escape").await;
    }

    // Claude can paint the menu before its key handler is ready. Only repeat
    // a keystroke while the screen still shows the matching menu selection.
    let mut confirmed = false;
    for _ in 0..16 {
        match trust_selection(&pane.frame()?) {
            Some(false) => pane.key("Down").await?,
            Some(true) => {
                pane.key("Enter").await?;
                confirmed = true;
            }
            None if confirmed => return Ok(()),
            None => {}
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    anyhow::bail!("Claude Code did not finish confirming workspace trust")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_claudes_caption_without_its_timing_suffix() {
        for (line, expected) in [
            ("✻ Combobulating… (2s · thinking)", Some("Combobulating…")),
            (
                "· Checking files... (running hook)",
                Some("Checking files..."),
            ),
            ("● An assistant message…", None),
            ("✻ Churned for 2s · done", None),
        ] {
            assert_eq!(spinner_caption(line).as_deref(), expected);
        }
    }
}
