//! Composer frame: a thick mode-colored bar on the left of a tinted surface,
//! with mode, model and key hints under the input.
//!
//! ```text
//! ▌
//! ▌ fix the flaky test in tui
//! ▌
//! ▌ Approve  claude-opus-5-5
//! ```
//!
//! Bypass is the default policy mode, so it gets no label and the bar uses
//! the theme accent; every other mode (or shell input) colors the bar and
//! names itself on the info line.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    symbols::border,
    text::{Line, Span},
    widgets::{Block, Borders, Padding},
};
use roder_api::policy_mode::PolicyMode;
use tui_textarea::TextArea;

use super::Theme;
use super::composer::{ComposerMode, composer_mode_label};

/// Visible text rows the composer may grow to before it scrolls.
const MAX_TEXT_ROWS: u16 = 6;
/// Rows of chrome: one padding row above the text, a spacer and the info
/// line below it.
const CHROME_ROWS: u16 = 3;
/// Left half block: noticeably thicker than a box-drawing bar.
const BAR: &str = "\u{258c}";

/// Inputs needed to decorate the composer for the current frame.
#[derive(Clone, Copy)]
pub(super) struct ComposerChrome<'a> {
    pub(super) theme: Theme,
    pub(super) mode: ComposerMode,
    pub(super) policy_mode: PolicyMode,
    pub(super) agent_mode: Option<&'a str>,
    /// Active model id, shown on the info line.
    pub(super) model: &'a str,
}

impl ComposerChrome<'_> {
    fn mode_style(&self) -> Style {
        if self.mode.is_shell() {
            self.theme.shell().add_modifier(Modifier::BOLD)
        } else {
            self.theme.policy_mode(self.policy_mode)
        }
    }

    fn bar_style(&self) -> Style {
        if self.mode.is_shell() || self.policy_mode != PolicyMode::Bypass {
            self.mode_style()
        } else {
            self.theme.accent()
        }
    }

    fn label(&self) -> String {
        let label = composer_mode_label(self.policy_mode, self.agent_mode);
        match (self.mode.is_shell(), label.is_empty()) {
            (true, true) => "shell".to_string(),
            (true, false) => format!("shell \u{b7} {label}"),
            (false, _) => label,
        }
    }

    fn surface(&self) -> Style {
        Style::default().bg(self.theme.user_message_bg)
    }
}

/// Apply the composer block, colors, and row limits to the textarea.
pub(super) fn apply_composer_style(composer: &mut TextArea<'static>, chrome: ComposerChrome<'_>) {
    let surface = chrome.surface();
    let block = Block::default()
        .borders(Borders::LEFT)
        .border_set(border::Set {
            vertical_left: BAR,
            ..border::PLAIN
        })
        .border_style(chrome.bar_style().patch(surface))
        .style(surface)
        .padding(Padding::new(1, 1, 1, CHROME_ROWS - 1));
    composer.set_block(block);

    let text_style = chrome.theme.text().patch(surface);
    composer.set_style(text_style);
    composer.set_cursor_style(
        Style::default()
            .fg(chrome.theme.text)
            .bg(super::composer::cursor_color(chrome.theme)),
    );
    composer.set_cursor_line_style(text_style);
    let placeholder = if chrome.mode.is_shell() {
        chrome.theme.shell()
    } else {
        chrome.theme.muted()
    };
    composer.set_placeholder_text(chrome.mode.placeholder());
    composer.set_placeholder_style(placeholder.patch(surface).add_modifier(Modifier::ITALIC));
    composer.set_min_rows(CHROME_ROWS + 1);
    composer.set_max_rows(CHROME_ROWS + MAX_TEXT_ROWS);
}

/// Total rows the composer needs at `width`.
pub(super) fn composer_height(composer: &mut TextArea<'static>, width: u16) -> u16 {
    composer.measure(width).preferred_rows
}

/// Render the composer and its info line into `area`.
pub(super) fn render_composer(
    f: &mut Frame<'_>,
    area: Rect,
    composer: &TextArea<'static>,
    chrome: ComposerChrome<'_>,
    hints: &[String],
) {
    f.render_widget(composer, area);

    let inner = composer.block().map_or(area, |block| block.inner(area));
    let y = area.bottom().saturating_sub(1);
    // Skip the info line when the composer is squeezed onto its text rows.
    if inner.width == 0 || y < inner.bottom() {
        return;
    }
    let surface = chrome.surface();
    let label = chrome.label();
    let mut spans = Vec::new();
    if !label.is_empty() {
        spans.push(Span::styled(label, chrome.mode_style().patch(surface)));
        spans.push(Span::styled("  ", surface));
    }
    spans.push(Span::styled(
        chrome.model.to_string(),
        chrome.theme.muted().patch(surface),
    ));
    let mut width = spans.iter().map(Span::width).sum::<usize>();
    for hint in hints {
        let span = Span::styled(format!("  {hint}"), chrome.theme.muted().patch(surface));
        if width + span.width() <= usize::from(inner.width) {
            width += span.width();
            spans.push(span);
        }
    }
    f.buffer_mut()
        .set_line(inner.x, y, &Line::from(spans), inner.width);
}

#[cfg(test)]
#[path = "composer_render_tests.rs"]
mod tests;
