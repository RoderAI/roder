//! Pointer selection over shaped transcript blocks, including wrapped Markdown.
use crate::workspace::Workspace;
use gpui::{prelude::*, *};
use std::{cell::RefCell, collections::BTreeMap, ops::Range};

pub type BlockId = (usize, usize);
type Position = (BlockId, usize);

struct Block {
    text: String,
    // Keep offsets in displayed UTF-8 bytes, but omit generated link arrows on copy.
    decorations: Vec<Range<usize>>,
}

impl Block {
    fn selected_text(&self, range: Range<usize>) -> Option<String> {
        let mut text = self.text.get(range.clone())?.to_owned();
        for decoration in self.decorations.iter().rev() {
            let start = decoration.start.max(range.start);
            let end = decoration.end.min(range.end);
            if start < end {
                text.replace_range(start - range.start..end - range.start, "");
            }
        }
        (!text.is_empty()).then_some(text)
    }
}

#[derive(Default)]
pub struct Selection {
    anchor: Option<Position>,
    head: Option<Position>,
    blocks: RefCell<BTreeMap<BlockId, Block>>,
}
impl Selection {
    pub fn begin_frame(&self) {
        let selection = self.anchor.zip(self.head).filter(|(a, b)| a != b);
        self.blocks.borrow_mut().retain(|id, _| {
            selection.is_some_and(|(a, b)| a.0.min(b.0) <= *id && *id <= a.0.max(b.0))
        });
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
    pub fn copy(&self) -> Option<String> {
        let mut parts = Vec::new();
        for (id, block) in self.blocks.borrow().iter() {
            if let Some(range) = self.span(*id, block.text.len())
                && let Some(part) = block.selected_text(range)
            {
                parts.push(part);
            }
        }
        (!parts.is_empty()).then(|| parts.join("\n"))
    }
    pub fn highlights(
        &self,
        id: BlockId,
        text: &str,
        runs: Vec<(Range<usize>, HighlightStyle)>,
        decorations: Vec<Range<usize>>,
        accent: Rgba,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        self.blocks.borrow_mut().insert(
            id,
            Block {
                text: text.into(),
                decorations,
            },
        );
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
    div()
        .cursor_text()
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
    use super::Selection;
    use gpui::rgb;

    #[test]
    fn copy_omits_only_the_inserted_decorations_in_either_direction() {
        let mut selection = Selection::default();
        let text = "↗ café↗ + docs↗.";
        let a = "↗ café".len();
        let b = "↗ café↗ + docs".len();
        let id = (0, 0);
        selection.highlights(id, text, vec![], vec![a..a + 3, b..b + 3], rgb(0));
        let start = (id, 0);
        let end = (id, text.len());
        for (from, to) in [(start, end), (end, start)] {
            selection.anchor = Some(from);
            selection.head = Some(to);
            assert_eq!(selection.copy().as_deref(), Some("↗ café + docs."));
        }
        selection.anchor = Some((id, a));
        selection.head = Some((id, a + 3));
        assert_eq!(selection.copy(), None);
    }
}
