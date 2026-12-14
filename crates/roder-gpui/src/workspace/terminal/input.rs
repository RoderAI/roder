use super::{Terminal, paint};
use alacritty_terminal::{
    grid::Scroll,
    index::{Column, Line, Point as Cell, Side},
    selection::{Selection, SelectionType},
    term::TermMode,
};
use gpui::{prelude::*, *};
use std::ops::Range;

fn encode(k: &Keystroke, mode: TermMode) -> Option<String> {
    let m = k.modifiers;
    let key = k.key.as_str();
    let modifier = 1 + m.shift as u8 + 2 * m.alt as u8 + 4 * m.control as u8;
    let arrow = match key {
        "up" => "A",
        "down" => "B",
        "left" => "D",
        "right" => "C",
        "home" => "H",
        "end" => "F",
        "f1" => "P",
        "f2" => "Q",
        "f3" => "R",
        "f4" => "S",
        _ => "",
    };
    if !arrow.is_empty() {
        return Some(if modifier != 1 {
            format!("\x1b[1;{modifier}{arrow}")
        } else if key.starts_with('f') || mode.contains(TermMode::APP_CURSOR) {
            format!("\x1bO{arrow}")
        } else {
            format!("\x1b[{arrow}")
        });
    }
    let code = match key {
        "insert" => 2,
        "delete" => 3,
        "pageup" => 5,
        "pagedown" => 6,
        "f5" => 15,
        "f6" => 17,
        "f7" => 18,
        "f8" => 19,
        "f9" => 20,
        "f10" => 21,
        "f11" => 23,
        "f12" => 24,
        _ => 0,
    };
    if code != 0 {
        return Some(if modifier == 1 {
            format!("\x1b[{code}~")
        } else {
            format!("\x1b[{code};{modifier}~")
        });
    }
    let ch = match key {
        "enter" => '\r',
        "escape" => '\x1b',
        "backspace" => '\x7f',
        "tab" if m.shift => return Some("\x1b[Z".into()),
        "tab" => '\t',
        "space" | "2" if m.control => '\0',
        "?" | "8" if m.control => '\x7f',
        "/" | "-" if m.control => '\x1f',
        _ if m.control && key.len() == 1 => (key.as_bytes()[0] & 31) as char,
        _ if m.alt && k.key_char.is_none() && key.len() == 1 => key.as_bytes()[0] as char,
        _ => return None,
    };
    Some(if m.alt {
        format!("\x1b{ch}")
    } else {
        ch.to_string()
    })
}

fn paste(text: &str, bracketed: bool) -> String {
    let clean = text
        .replace(['\x1b', '\0', '\x03'], "")
        .replace("\r\n", "\n");
    if bracketed {
        format!("\x1b[200~{clean}\x1b[201~")
    } else {
        clean.replace('\n', "\r")
    }
}

impl Terminal {
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let m = k.modifiers;
        let key = k.key.as_str();
        if m.control && (matches!(key, "`" | "grave" | "~") || (m.shift && key == "p")) {
            return;
        }
        let primary = m.platform || (!cfg!(target_os = "macos") && m.control && m.shift);
        let mode = self.session.mode();
        match key {
            "f" if primary => {
                self.find = Some(String::new());
                self.search(None);
            }
            "a" if primary && self.find.is_none() => self.select_all(),
            "v" if primary && self.find.is_some() => {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    self.insert_text(&text);
                }
            }
            "escape" if self.find.is_some() => {
                self.find = None;
                self.marked.clear();
            }
            "enter" if self.find.is_some() => {
                self.search(Some(if m.shift { Side::Left } else { Side::Right }))
            }
            "backspace" if self.find.is_some() => {
                if let Some(query) = &mut self.find {
                    query.pop();
                }
                self.search(None);
            }
            _ if self.find.is_some() && !m.platform && !m.control => return,
            _ if self.find.is_some() && m.control => (),
            "c" if primary => {
                if let Some(text) = self
                    .session
                    .term
                    .lock()
                    .selection_to_string()
                    .filter(|s| !s.is_empty())
                {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }
            "v" if primary => {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    self.session
                        .input(paste(&text, mode.contains(TermMode::BRACKETED_PASTE)));
                }
            }
            "+" | "=" if primary => self.font_size = (self.font_size + 1.).min(32.),
            "-" if primary => self.font_size = (self.font_size - 1.).max(9.),
            "0" if primary => self.font_size = 14.,
            "pageup" | "pagedown" if m.shift => {
                self.session.term.lock().scroll_display(if key == "pageup" {
                    Scroll::PageUp
                } else {
                    Scroll::PageDown
                })
            }
            "left" if m.platform && !m.control => self.session.input("\x01"),
            "right" if m.platform && !m.control => self.session.input("\x05"),
            _ if m.platform => return,
            _ if !self.marked.is_empty() => return,
            _ => {
                if let Some(data) = encode(k, mode) {
                    self.session.input(data);
                } else if !m.control {
                    return;
                }
            }
        }
        cx.stop_propagation();
        w.prevent_default();
        cx.notify();
    }

    fn cell(&self, pos: Point<Pixels>) -> (Cell, Side) {
        let size = self.session.size;
        let delta = pos - self.bounds.origin;
        let x = (f32::from(delta.x) / size.width as f32).clamp(0., size.cols as f32 - 0.001);
        let y = (f32::from(delta.y) / size.height as f32).clamp(0., size.rows as f32 - 1.);
        (
            Cell::new(Line(y as i32), Column(x as usize)),
            if x.fract() < 0.5 {
                Side::Left
            } else {
                Side::Right
            },
        )
    }

    fn report(&self, pos: Point<Pixels>, button: u8, release: bool, m: Modifiers) -> bool {
        let mode = self.session.mode();
        if m.shift || !mode.intersects(TermMode::MOUSE_MODE) {
            return false;
        }
        let (cell, _) = self.cell(pos);
        let (x, y) = (cell.column.0 + 1, cell.line.0 as usize + 1);
        let mods = 8 * m.alt as u8 + 16 * m.control as u8;
        if mode.contains(TermMode::SGR_MOUSE) {
            let suffix = if release { 'm' } else { 'M' };
            self.session
                .input(format!("\x1b[<{};{x};{y}{suffix}", button + mods));
        } else if x <= 223 && y <= 223 {
            let code = if release { 3 } else { button };
            self.session.input(vec![
                27,
                91,
                77,
                32 + code + mods,
                32 + x as u8,
                32 + y as u8,
            ]);
        }
        true
    }

    fn down(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        w.focus(&self.focus, cx);
        cx.stop_propagation();
        self.dragging = false;
        let button = match e.button {
            MouseButton::Left => 0,
            MouseButton::Middle => 1,
            _ => 2,
        };
        if self.report(e.position, button, false, e.modifiers) || button != 0 {
            return;
        }
        let (mut cell, side) = self.cell(e.position);
        let mut t = self.session.term.lock();
        cell.line.0 -= t.grid().display_offset() as i32;
        let ty = match e.click_count {
            2 => SelectionType::Semantic,
            3.. => SelectionType::Lines,
            _ if e.modifiers.alt => SelectionType::Block,
            _ => SelectionType::Simple,
        };
        t.selection = Some(Selection::new(ty, cell, side));
        self.dragging = true;
        cx.notify();
    }

    fn movement(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let mode = self.session.mode();
        if self.dragging && e.pressed_button == Some(MouseButton::Left) {
            let (mut cell, side) = self.cell(e.position);
            let mut t = self.session.term.lock();
            cell.line.0 -= t.grid().display_offset() as i32;
            if let Some(sel) = t.selection.as_mut() {
                sel.update(cell, side);
            }
            cx.notify();
        } else if mode.contains(TermMode::MOUSE_MOTION)
            || e.pressed_button.is_some() && mode.contains(TermMode::MOUSE_DRAG)
        {
            let button = match e.pressed_button {
                Some(MouseButton::Left) => 0,
                Some(MouseButton::Middle) => 1,
                Some(MouseButton::Right) => 2,
                _ => 3,
            };
            self.report(e.position, 32 + button, false, e.modifiers);
        }
    }

    fn up(&mut self, e: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        if !self.dragging {
            let button = match e.button {
                MouseButton::Left => 0,
                MouseButton::Middle => 1,
                _ => 2,
            };
            self.report(e.position, button, true, e.modifiers);
        }
        self.dragging = false;
    }

    fn wheel(&mut self, e: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let line = px(self.session.size.height as f32);
        self.scroll += e.delta.pixel_delta(line * 3.).y / line;
        let n = (self.scroll as i32).clamp(-100, 100);
        self.scroll = self.scroll.fract();
        let mode = self.session.mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !e.modifiers.shift {
            for _ in 0..n.abs() {
                self.report(e.position, if n > 0 { 64 } else { 65 }, false, e.modifiers);
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL)
            && !e.modifiers.shift
        {
            let seq = match (mode.contains(TermMode::APP_CURSOR), n > 0) {
                (true, true) => "\x1bOA",
                (true, false) => "\x1bOB",
                (false, true) => "\x1b[A",
                _ => "\x1b[B",
            };
            self.session.input(seq.repeat(n.unsigned_abs() as usize));
        } else {
            self.session.term.lock().scroll_display(Scroll::Delta(n));
            cx.notify();
        }
    }
}

impl Render for Terminal {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let focus = self.focus.clone();
        let mut body = div()
            .id("terminal-grid")
            .relative()
            .track_focus(&focus)
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .px_2()
            .py_1()
            .bg(rgb(paint::BACKGROUND))
            .cursor_text()
            .on_key_down(cx.listener(Self::key))
            .on_key_up(|_, _, cx| cx.stop_propagation())
            .on_mouse_move(cx.listener(Self::movement))
            .on_scroll(cx.listener(Self::wheel));
        for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
            body = body
                .on_mouse_down(button, cx.listener(Self::down))
                .on_mouse_up(button, cx.listener(Self::up));
        }
        body.child(
            canvas(
                |_, _, _| (),
                move |bounds, _, w, cx| {
                    entity.update(cx, |term, cx| term.paint(bounds, w, cx));
                    w.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                },
            )
            .size_full(),
        )
        .when_some(self.find.as_deref(), |d, query| {
            d.child(self.find_bar(query))
        })
    }
}

impl EntityInputHandler for Terminal {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let units: Vec<_> = self.marked.encode_utf16().collect();
        let text = String::from_utf16(units.get(r.clone())?).ok()?;
        *actual = Some(r);
        Some(text)
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.marked.encode_utf16().count();
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.marked.is_empty()).then(|| 0..self.marked.encode_utf16().count())
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if !self.marked.is_empty() {
            let text = std::mem::take(&mut self.marked);
            self.insert_text(&text);
            cx.notify();
        }
    }
    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked.clear();
        self.insert_text(text);
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked = text.to_owned();
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let pos = self.session.term.lock().grid().cursor.point;
        let s = self.session.size;
        let origin = self.bounds.origin
            + point(
                px(pos.column.0 as f32 * s.width as f32),
                px(pos.line.0 as f32 * s.height as f32),
            );
        Some(Bounds::new(
            origin,
            size(px(s.width as f32), px(s.height as f32)),
        ))
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{Keystroke, TermMode, encode, paste};
    #[test]
    fn terminal_keys_respect_application_mode() {
        for (key, mode, expected) in [
            ("ctrl-c", TermMode::NONE, "\x03"),
            ("ctrl-d", TermMode::NONE, "\x04"),
            ("up", TermMode::APP_CURSOR, "\x1bOA"),
            ("shift-tab", TermMode::NONE, "\x1b[Z"),
            ("ctrl-left", TermMode::NONE, "\x1b[1;5D"),
        ] {
            assert_eq!(
                encode(&Keystroke::parse(key).unwrap(), mode).as_deref(),
                Some(expected)
            );
        }
    }
    #[test]
    fn paste_preserves_multiline_input_without_embedded_end_marker() {
        assert_eq!(paste("a\r\nb", false), "a\rb");
        assert_eq!(paste("a\n\x1b[201~", true), "\x1b[200~a\n[201~\x1b[201~");
    }
}
