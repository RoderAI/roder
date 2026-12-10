//! Pointer selection over shaped transcript blocks, including wrapped Markdown.
use crate::workspace::Workspace;
use gpui::{prelude::*, *};
use std::{cell::RefCell, collections::BTreeMap, ops::Range};

pub type BlockId = (usize, usize);
type Position = (BlockId, usize);
#[derive(Default)]
pub struct Selection {
    anchor: Option<Position>,
    head: Option<Position>,
    blocks: RefCell<BTreeMap<BlockId, String>>,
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
    pub fn register(&self, id: BlockId, text: &str) {
        self.blocks.borrow_mut().insert(id, text.into());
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
        for (id, text) in self.blocks.borrow().iter() {
            if let Some(range) = self.span(*id, text.len())
                && let Some(part) = text.get(range)
            {
                parts.push(part.to_owned());
            }
        }
        (!parts.is_empty()).then(|| parts.join("\n"))
    }
    pub fn highlights(
        &self,
        id: BlockId,
        text: &str,
        runs: Vec<(Range<usize>, HighlightStyle)>,
        accent: Rgba,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        self.register(id, text);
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
