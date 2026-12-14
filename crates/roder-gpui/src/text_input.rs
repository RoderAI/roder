//! GPUI uses UTF-16 offsets for platform input. The controller stores Unicode
//! character positions and owns the committed text. Preedit stays in the view.
use crate::{composer::byte_offset, workspace::Workspace};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use gpui::*;
use roder_tui::NativeInput;
use std::ops::Range;

pub(crate) struct Composition {
    replaced: Range<usize>,
    text: String,
    selected: Range<usize>,
}

fn byte(text: &str, units: usize) -> usize {
    let mut offset = 0;
    for (index, ch) in text.char_indices() {
        if offset + ch.len_utf16() > units {
            return index;
        }
        offset += ch.len_utf16();
    }
    text.len()
}
fn bytes(text: &str, r: Range<usize>) -> Range<usize> {
    byte(text, r.start)..byte(text, r.end)
}
fn units(text: &str, r: Range<usize>) -> Range<usize> {
    text[..r.start].encode_utf16().count()..text[..r.end].encode_utf16().count()
}
fn position(text: &str, byte: usize) -> (usize, usize) {
    let prefix = &text[..byte];
    (
        prefix.bytes().filter(|b| *b == b'\n').count(),
        prefix.rsplit('\n').next().unwrap_or("").chars().count(),
    )
}

impl Workspace {
    pub(crate) fn document(&self) -> (String, Range<usize>, Option<Range<usize>>) {
        let (mut text, selection) = if let Some(s) = &self.switcher {
            (s.query.clone(), s.selection.clone())
        } else if let Some((query, selected)) = self.model_query() {
            let start = if selected { 0 } else { query.len() };
            (query.to_owned(), start..query.len())
        } else {
            self.editor().map_or_else(
                || (String::new(), 0..0),
                |f| {
                    let (start, end) = f.selection.unwrap_or((f.cursor, f.cursor));
                    (
                        f.composer.clone(),
                        byte_offset(&f.composer, start)..byte_offset(&f.composer, end),
                    )
                },
            )
        };
        if let Some(c) = &self.composition
            && text.get(c.replaced.clone()).is_some()
        {
            text.replace_range(c.replaced.clone(), &c.text);
            let start = c.replaced.start;
            return (
                text,
                start + c.selected.start..start + c.selected.end,
                Some(start..start + c.text.len()),
            );
        }
        (text, selection, None)
    }

    fn commit(&mut self, replacement: Option<Range<usize>>, text: &str) {
        let composition = self.composition.take();
        if let Some(s) = &mut self.switcher {
            let range = composition
                .map(|c| c.replaced)
                .or_else(|| replacement.map(|r| bytes(&s.query, r)));
            s.replace(range, text);
            return;
        }
        self.selection.clear();
        if let Some(f) = self.editor() {
            let range = composition
                .map(|c| c.replaced)
                .or_else(|| replacement.map(|r| bytes(&f.composer, r)));
            if let Some(range) = range {
                if f.composer.get(range.clone()).is_none() {
                    return;
                }
                for (at, extend) in [(range.start, false), (range.end, true)] {
                    if extend && range.is_empty() {
                        break;
                    }
                    let (line, column) = position(&f.composer, at);
                    self.send(NativeInput::PositionComposer {
                        thread: f.thread_id.clone(),
                        line,
                        column,
                        extend,
                    });
                }
                if text.is_empty() && !range.is_empty() {
                    self.event(Event::Key(KeyEvent::new(
                        KeyCode::Backspace,
                        KeyModifiers::NONE,
                    )));
                }
            }
        }
        if text.contains(['\n', '\r', '\t']) {
            self.event(Event::Paste(text.to_owned()));
        } else {
            for c in text.chars().filter(|c| !c.is_control()) {
                self.event(Event::Key(KeyEvent::new(
                    KeyCode::Char(c),
                    KeyModifiers::NONE,
                )));
            }
        }
    }
}

impl EntityInputHandler for Workspace {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let (text, _, _) = self.document();
        let slice = bytes(&text, range);
        *actual = Some(units(&text, slice.clone()));
        Some(text.get(slice)?.into())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let (text, sel, _) = self.document();
        Some(UTF16Selection {
            range: units(&text, sel),
            reversed: false,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let (text, _, marked) = self.document();
        marked.map(|m| units(&text, m))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(c) = &self.composition {
            let text = c.text.clone();
            self.commit(None, &text);
            cx.notify();
        }
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit(range, text);
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (value, sel, _) = self.document();
        let replaced = self
            .composition
            .as_ref()
            .map(|c| c.replaced.clone())
            .unwrap_or_else(|| range.map_or(sel, |r| bytes(&value, r)));
        let selected = selected.map_or(text.len()..text.len(), |r| bytes(text, r));
        self.composition = Some(Composition {
            replaced,
            text: text.into(),
            selected,
        });
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (text, _, _) = self.document();
        let layout = self.layout.borrow();
        if self.editor().is_some()
            && let Some(layout) = layout.as_ref()
            && let Some(origin) = layout.position_for_index(byte(&text, r.start))
        {
            return Some(Bounds::new(origin, size(px(1.), layout.line_height())));
        }
        Some(bounds)
    }
    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.editor()?;
        let (text, _, _) = self.document();
        let layout = self.layout.borrow();
        let at = layout
            .as_ref()?
            .index_for_position(point)
            .unwrap_or_else(|at| at)
            .min(text.len());
        Some(text[..at].encode_utf16().count())
    }
}
