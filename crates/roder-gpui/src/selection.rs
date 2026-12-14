//! Pointer selection over shaped transcript blocks, including wrapped Markdown.
use crate::workspace::Workspace;
use gpui::{prelude::*, *};
use roder_tui::NativeMessage;
use std::{ops::Range, sync::Arc};

pub type BlockId = (usize, usize);
type Position = (BlockId, usize);

#[derive(Default)]
pub struct Selection {
    anchor: Option<Position>,
    head: Option<Position>,
}

impl Selection {
    pub fn prepend(&mut self, rows: usize) {
        if rows == 0 || self.anchor.is_none() {
            return;
        }
        for ((row, _), _) in self.anchor.iter_mut().chain(self.head.iter_mut()) {
            *row += rows;
        }
    }
    pub fn clear(&mut self) {
        self.anchor = None;
        self.head = None;
    }
    pub fn is_active(&self) -> bool {
        self.anchor != self.head
    }
    fn span(&self, id: BlockId, len: usize) -> Option<Range<usize>> {
        let a = self.anchor?;
        let b = self.head?;
        let (start, end) = (a.min(b), a.max(b));
        if id < start.0 || id > end.0 {
            return None;
        }
        let left = if id == start.0 { start.1.min(len) } else { 0 };
        let right = if id == end.0 { end.1.min(len) } else { len };
        (left < right).then_some(left..right)
    }
    /// Recreate the same text runs as the renderer on demand. A Shift-click
    /// can span thousands of rows that the virtual list has never painted.
    pub fn copy(
        &self,
        messages: &[Arc<NativeMessage>],
        visible: impl Fn(usize) -> bool,
    ) -> Option<String> {
        let (a, b) = self.anchor.zip(self.head)?;
        let ((first, _), _) = a.min(b);
        let (last, _) = a.max(b);
        let mut result = String::new();
        for (offset, message) in messages.get(first..=last.0)?.iter().enumerate() {
            if !visible(first + offset) {
                continue;
            }
            let mut index = 0;
            let mut append = |text: &str, separator: &str, decorations: &[Range<usize>]| {
                let id = (first + offset, index);
                index += 1;
                let Some(range) = self.span(id, text.len()) else {
                    if text.is_empty() && !result.is_empty() && id < last {
                        // Preserve empty cells between the endpoints.
                        result.push_str(separator);
                    }
                    return;
                };
                let Some(part) = text.get(range.clone()) else {
                    return;
                };
                let prev = result.len();
                if !result.is_empty() {
                    result.push_str(separator);
                }
                let start = result.len();
                result.push_str(part);
                for decoration in decorations.iter().rev() {
                    let left = decoration.start.max(range.start);
                    let right = decoration.end.min(range.end);
                    if left < right {
                        result.replace_range(
                            start + left - range.start..start + right - range.start,
                            "",
                        );
                    }
                }
                if result.len() == start {
                    result.truncate(prev);
                }
            };
            if matches!(message.role, "Roder" | "Plan") {
                crate::markdown::copy_blocks(&message.text, append);
            } else if matches!(message.role, "Compaction" | "Compacting") {
                for (part, separator) in crate::conversation::compaction::parts(&message.text) {
                    append(part, if part.is_empty() { "" } else { separator }, &[]);
                }
            } else if message.tools.is_empty() {
                let (body, _) = crate::images::message_parts(message);
                if !body.is_empty() {
                    append(body, "\n", &[]);
                }
            }
        }
        (!result.is_empty()).then_some(result)
    }
    pub fn highlights(
        &self,
        id: BlockId,
        text: &str,
        runs: Vec<(Range<usize>, HighlightStyle)>,
        accent: Rgba,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let Some(sel) = self
            .span(id, text.len())
            .filter(|r| text.get(r.clone()).is_some())
        else {
            return runs;
        };
        let mut edges = vec![0, text.len(), sel.start, sel.end];
        for (r, _) in &runs {
            edges.extend([r.start, r.end]);
        }
        edges.sort_unstable();
        edges.dedup();
        let mut styles = runs.into_iter().peekable();
        edges
            .windows(2)
            .map(|pair| {
                let start = pair[0];
                while styles.peek().is_some_and(|(r, _)| r.end <= start) {
                    styles.next();
                }
                let mut style = styles
                    .peek()
                    .filter(|(r, _)| r.contains(&start))
                    .map(|(_, s)| *s)
                    .unwrap_or_default();
                if sel.contains(&start) {
                    style.background_color = Some(accent.opacity(0.35).into());
                }
                (start..pair[1], style)
            })
            .collect()
    }
}

pub fn selectable(
    row: Div,
    id: BlockId,
    text_len: usize,
    layout: TextLayout,
    cx: &Context<Workspace>,
) -> Div {
    let at = move |p| {
        (
            id,
            layout
                .index_for_position(p)
                .unwrap_or_else(|nearest| nearest)
                .min(text_len),
        )
    };
    let down = at.clone();
    row.cursor_text()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                let point = down(e.position);
                if !e.modifiers.shift || app.selection.anchor.is_none() {
                    app.selection.anchor = Some(point);
                }
                app.selection.head = Some(point);
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(move |app, e: &MouseMoveEvent, _, cx| {
            if e.pressed_button == Some(MouseButton::Left) && app.selection.anchor.is_some() {
                let head = Some(at(e.position));
                if head != app.selection.head {
                    app.selection.head = head;
                    cx.notify();
                }
            }
        }))
}
#[cfg(test)]
mod tests {
    use super::{Arc, NativeMessage, Selection};
    use ratatui::style::Color;

    fn message(role: &'static str, text: &str) -> Arc<NativeMessage> {
        Arc::new(NativeMessage {
            role,
            prompt: None,
            completed_reply: None,
            text: text.into(),
            detail: None,
            color: Color::Reset,
            tools: vec![],
            images: vec![],
        })
    }

    #[test]
    fn compaction_copy_restores_metric_separators() {
        let selection = Selection {
            anchor: Some(((0, 0), 0)),
            head: Some(((0, 2), usize::MAX)),
        };
        for body in [
            "Context compacted: ~336K → ~24K tokens · 46s",
            "Context compacted: 320ms",
            "Context compacted",
        ] {
            assert_eq!(
                selection
                    .copy(&[message("Compaction", body)], |_| true)
                    .as_deref(),
                Some(body)
            );
        }
    }

    #[test]
    fn selection_moves_with_the_anchor_when_history_arrives() {
        let mut selection = Selection {
            anchor: Some(((4, 0), 6)),
            head: Some(((4, 0), 0)),
        };
        selection.prepend(78);
        let mut messages = vec![message("You", "earlier"); 82];
        messages.push(message("Roder", "pinned"));
        assert_eq!(
            selection.copy(&messages, |_| true).as_deref(),
            Some("pinned")
        );
        assert_eq!(selection.head, Some(((82, 0), 0)));
    }

    #[test]
    fn copy_omits_only_generated_arrows_in_either_direction() {
        let messages = [message(
            "Roder",
            "↗ [café](https://example.org) + [docs](https://example.com).",
        )];
        let start = ((0, 0), 0);
        let end = ((0, 0), usize::MAX);
        for (from, to) in [(start, end), (end, start)] {
            let selection = Selection {
                anchor: Some(from),
                head: Some(to),
            };
            assert_eq!(
                selection.copy(&messages, |_| true).as_deref(),
                Some("↗ café + docs.")
            );
        }
        let a = "↗ café".len();
        let selection = Selection {
            anchor: Some(((0, 0), a)),
            head: Some(((0, 0), a + "\u{202f}↗\u{fe0e}".len())),
        };
        assert_eq!(selection.copy(&messages, |_| true), None);
    }

    #[test]
    fn distant_selection_includes_never_mounted_messages_in_order() {
        let mut messages = vec![message("You", "skip begin")];
        messages.extend(vec![message("Roder", "**middle**"); 1_000]);
        messages.push(message(
            "Roder",
            "1. Measure\n\n|Metric||Value|\n|---|---|---|\n|Time||1 ms|\n\n```\ncode\n```",
        ));
        messages.push(message("You", "end skip"));
        let selection = Selection {
            anchor: Some(((1_002, 0), 3)),
            head: Some(((0, 0), 5)),
        };
        assert_eq!(
            selection
                .copy(&messages, |i| i == 0 || i == 1002)
                .as_deref(),
            Some("begin\nend")
        );
        let copied = selection.copy(&messages, |_| true).unwrap();
        assert_eq!(
            copied,
            format!(
                "begin\n{}1. Measure\nMetric\t\tValue\nTime\t\t1 ms\ncode\nend",
                "middle\n".repeat(1_000)
            )
        );
        let cell = Selection {
            anchor: Some(((1_001, 7), 4)),
            head: Some(((1_001, 6), 0)),
        };
        assert_eq!(cell.copy(&messages, |_| true).as_deref(), Some("1 ms"));
    }
}
