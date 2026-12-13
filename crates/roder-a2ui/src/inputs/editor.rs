//! A small GPUI editor with a native input context. The platform uses UTF-16
//! offsets, GPUI shapes UTF-8 and keyboard navigation uses grapheme clusters.
mod ime;

use super::*;
use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

#[derive(Clone)]
struct Config {
    change: Change,
    theme: Theme,
    placeholder: String,
    label: String,
    role: Role,
    disabled: bool,
    invalid: bool,
    rows: u64,
}

struct Editor {
    config: Config,
    focus: FocusHandle,
    text: String,
    // Number fields can temporarily contain e.g. "1." while the bound value is 1.
    bound: Value,
    anchor: usize,
    cursor: usize,
    mark: Option<Range<usize>>,
    layout: Option<TextLayout>,
    scroll: ScrollHandle,
    selecting: bool,
    reveal: bool,
}

impl Input<'_> {
    pub(super) fn editor(&self, kind: &str, w: &mut Window, cx: &mut App) -> AnyElement {
        let p = self.props;
        let role = match p["variant"].as_str() {
            Some("longText") => Role::MultilineTextInput,
            Some("obscured") => Role::PasswordInput,
            Some("number") => Role::NumberInput,
            Some("email") => Role::EmailInput,
            Some("tel") => Role::PhoneNumberInput,
            Some("url") => Role::UrlInput,
            _ if kind == "TextArea" => Role::MultilineTextInput,
            _ => Role::TextInput,
        };
        let config = Config {
            change: self.change.clone(),
            theme: self.theme,
            placeholder: p["placeholder"].as_str().unwrap_or("").to_owned(),
            label: self.accessible(),
            role,
            disabled: self.disabled(),
            invalid: p["invalid"] == true,
            rows: p["rows"].as_u64().unwrap_or(3).clamp(1, 12),
        };
        let editor = w.use_keyed_state(self.id.clone(), cx, |_, cx| Editor {
            config: config.clone(),
            focus: cx.focus_handle().tab_stop(true),
            text: String::new(),
            bound: Value::Null,
            anchor: 0,
            cursor: 0,
            mark: None,
            layout: None,
            scroll: ScrollHandle::new(),
            selecting: false,
            reveal: false,
        });
        editor.update(cx, |e, _| {
            if e.bound != p["value"] || e.config.role != role {
                e.bound = p["value"].clone();
                e.text = match &e.bound {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    _ => String::new(),
                };
                e.cursor = e.text.len();
                e.anchor = e.cursor;
                e.mark = None;
            }
            e.config = config;
        });
        editor.into_any_element()
    }
}

fn previous(text: &str, at: usize) -> usize {
    text[..at]
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(start, _)| start)
}
fn next(text: &str, at: usize) -> usize {
    at + text[at..].graphemes(true).next().map_or(0, str::len)
}

fn snap(text: &str, byte: usize) -> usize {
    let at = text.floor_char_boundary(byte.min(text.len()));
    let mut cursor = GraphemeCursor::new(at, text.len(), true);
    if cursor.is_boundary(text, 0) == Ok(true) {
        return at;
    }
    let left = cursor.prev_boundary(text, 0).ok().flatten().unwrap_or(0);
    let right = next(text, left);
    if at - left < right.saturating_sub(at) {
        left
    } else {
        right
    }
}

fn word_at(text: &str, at: usize) -> Range<usize> {
    let at = if at == text.len() {
        previous(text, at)
    } else {
        at
    };
    text.split_word_bound_indices()
        .find(|(start, word)| start + word.len() > at)
        .map_or(at..at, |(start, word)| start..start + word.len())
}

impl Editor {
    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    fn password(&self) -> bool {
        self.config.role == Role::PasswordInput
    }

    fn display_index(&self, index: usize) -> usize {
        if self.password() {
            self.text[..index].chars().count() * '•'.len_utf8()
        } else {
            index
        }
    }

    fn index_at(&self, position: Point<Pixels>) -> usize {
        let Some(layout) = &self.layout else { return 0 };
        let byte = layout
            .index_for_position(position)
            .unwrap_or_else(|nearest| nearest);
        let index = if self.password() {
            self.text
                .char_indices()
                .nth(byte / '•'.len_utf8())
                .map_or(self.text.len(), |(i, _)| i)
        } else {
            byte
        };
        snap(&self.text, index)
    }

    fn select(&mut self, index: usize, extend: bool, w: &Window, cx: &mut Context<Self>) {
        if !extend {
            self.anchor = index
        }
        self.cursor = index;
        self.reveal = true;
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn commit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.mark = None;
        let value = if self.config.role == Role::NumberInput {
            // Keep incomplete numbers visible to validation. Otherwise a
            // button could submit the previous value after a failed edit.
            self.text
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map(Value::from)
                .unwrap_or_else(|| Value::String(self.text.clone()))
        } else {
            Value::String(self.text.clone())
        };
        if self.bound != value {
            self.bound = value.clone();
            (self.config.change)("value", value, w, cx);
        }
    }

    fn mouse(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        w.focus(&self.focus, cx);
        w.request_virtual_keyboard();
        cx.stop_propagation();
        if self.mark.is_some() {
            return;
        }
        self.selecting = true;
        let i = self.index_at(e.position);
        if e.click_count >= 3 || (e.click_count == 2 && self.password()) {
            self.anchor = 0;
            self.select(self.text.len(), true, w, cx);
        } else if e.click_count == 2 {
            let word = word_at(&self.text, i);
            self.anchor = word.start;
            self.select(word.end, true, w, cx);
        } else {
            self.select(i, e.modifiers.shift, w, cx)
        }
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.mark.is_some() {
            return;
        }
        let k = &event.keystroke;
        let extend = k.modifiers.shift;
        let shortcut = k.modifiers.platform || (!cfg!(target_os = "macos") && k.modifiers.control);
        let range = self.selection();
        match k.key.as_str() {
            "a" if shortcut => {
                self.anchor = 0;
                self.select(self.text.len(), true, w, cx)
            }
            "v" if shortcut => {
                if let Some(item) = cx.read_from_clipboard() {
                    self.paste(item, w, cx)
                }
            }
            "c" | "x" if shortcut => {
                if !range.is_empty() && !self.password() {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.text[range].to_owned()));
                    if k.key == "x" {
                        self.replace_text_in_range(None, "", w, cx)
                    }
                }
            }
            "home" => self.select(0, extend, w, cx),
            "end" => self.select(self.text.len(), extend, w, cx),
            "left" | "right" => {
                let left = k.key == "left";
                let dest = if shortcut {
                    if left { 0 } else { self.text.len() }
                } else if !extend && !range.is_empty() {
                    if left { range.start } else { range.end }
                } else if left {
                    previous(&self.text, self.cursor)
                } else {
                    next(&self.text, self.cursor)
                };
                self.select(dest, extend, w, cx);
            }
            "up" | "down" => {
                if let Some(layout) = &self.layout
                    && let Some(mut pos) =
                        layout.position_for_index(self.display_index(self.cursor))
                {
                    pos.y += layout.line_height() * if k.key == "up" { -0.5 } else { 1.5 };
                    self.select(self.index_at(pos), extend, w, cx);
                }
            }
            "backspace" | "delete" => {
                if range.is_empty() {
                    self.anchor = if k.key == "delete" {
                        next(&self.text, self.cursor)
                    } else {
                        previous(&self.text, self.cursor)
                    };
                }
                self.replace_text_in_range(None, "", w, cx);
            }
            "enter" if self.config.role == Role::MultilineTextInput => {
                self.replace_text_in_range(None, "\n", w, cx)
            }
            "enter" => w.focus_next(cx),
            "escape" => w.blur(cx),
            _ => return tab(event, w, cx),
        }
        cx.stop_propagation();
        w.prevent_default();
    }

    fn paint_caret(&mut self, w: &mut Window) {
        if self.config.disabled || !self.focus.is_focused(w) {
            return;
        }
        let Some(layout) = &self.layout else { return };
        let Some(origin) = layout.position_for_index(self.display_index(self.cursor)) else {
            return;
        };
        let height = layout.line_height();
        if std::mem::take(&mut self.reveal) {
            let view = self.scroll.bounds();
            let offset = self.scroll.offset();
            let delta = point(
                (view.left() - origin.x).max(px(0.))
                    + (view.right() - origin.x - px(2.)).min(px(0.)),
                (view.top() - origin.y).max(px(0.))
                    + (view.bottom() - origin.y - height).min(px(0.)),
            );
            if delta != Point::default() {
                self.scroll.set_offset(offset + delta);
                w.request_animation_frame();
            }
        }
        if self.selection().is_empty() {
            w.paint_quad(fill(
                Bounds::new(origin, size(px(1.5), height)),
                self.config.theme.accent,
            ));
        }
    }
}

impl Render for Editor {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = &self.config;
        let theme = c.theme;
        let multiline = c.role == Role::MultilineTextInput;
        let empty = self.text.is_empty();
        let value = if self.password() {
            "•".repeat(self.text.chars().count())
        } else {
            self.text.clone()
        };
        let display = if empty {
            format!("{} ", c.placeholder)
        } else {
            format!("{value} ")
        };
        let highlight = if let Some(mark) = &self.mark {
            Some((
                mark.clone(),
                HighlightStyle {
                    underline: Some(UnderlineStyle {
                        color: Some(theme.accent),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    ..Default::default()
                },
            ))
        } else if self.focus.is_focused(w) && !self.selection().is_empty() {
            Some((
                self.selection(),
                HighlightStyle {
                    background_color: Some(theme.accent.opacity(0.28)),
                    ..Default::default()
                },
            ))
        } else {
            None
        };
        let styled = StyledText::new(display).with_highlights(
            highlight.map(|(r, s)| (self.display_index(r.start)..self.display_index(r.end), s)),
        );
        self.layout = Some(styled.layout().clone());
        let focus = self.focus.clone();
        let editor = cx.entity();
        let height = px(19. * if multiline { c.rows as f32 } else { 1. });
        div()
            .id("field")
            .role(c.role)
            .aria_label(c.label.clone())
            .aria_placeholder(c.placeholder.clone())
            .aria_value(value)
            .min_w_0()
            .w_full()
            .bg(theme.bg)
            .text_color(if empty { theme.muted } else { theme.text })
            .text_size(px(13.))
            .line_height(px(19.))
            .border_1()
            .border_color(if c.invalid {
                theme.danger
            } else {
                theme.border
            })
            .rounded(px(8.))
            .px(px(9.))
            .py(px(6.))
            .when(!c.disabled, |d| {
                d.track_focus(&self.focus)
                    .cursor(CursorStyle::IBeam)
                    .focus(move |s| s.border_color(theme.accent))
                    .on_key_down(cx.listener(Self::key))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse))
                    .on_mouse_move(cx.listener(|e, ev: &MouseMoveEvent, w, cx| {
                        if e.selecting && ev.pressed_button == Some(MouseButton::Left) {
                            e.select(e.index_at(ev.position), true, w, cx);
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|e, _, _, _| e.selecting = false),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|e, _, _, _| e.selecting = false),
                    )
            })
            .child(
                div()
                    .id("viewport")
                    .relative()
                    .h(height)
                    .track_scroll(&self.scroll)
                    .when(multiline, |d| d.overflow_y_scroll())
                    .when(!multiline, |d| d.overflow_x_scroll().whitespace_nowrap())
                    .child(styled)
                    .when(!c.disabled, |d| {
                        d.child(
                            canvas(
                                |_, _, _| (),
                                move |bounds, (), w, cx| {
                                    w.handle_input(
                                        &focus,
                                        ElementInputHandler::new(bounds, editor.clone()),
                                        cx,
                                    );
                                    editor.update(cx, |editor, _| editor.paint_caret(w));
                                },
                            )
                            .absolute()
                            .inset_0(),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_by_grapheme_cluster() {
        let text = "a🧑‍💻e\u{301}";
        let b = next(text, 1);
        assert_eq!(&text[1..b], "🧑‍💻");
        assert_eq!(next(text, b), text.len());
        assert_eq!(previous(text, b), 1);
        assert_eq!(previous(text, text.len()), b);
    }

    #[test]
    fn pointer_hits_stay_outside_composed_graphemes() {
        let text = "a🧑‍💻e\u{301}";
        let end = next(text, 1);
        assert_eq!(snap(text, 5), 1);
        assert_eq!(snap(text, 8), end);
        assert_eq!(snap(text, end + 1), end);
        assert_eq!(snap(text, usize::MAX), text.len());
    }

    #[test]
    fn double_click_selects_unicode_words() {
        let text = "one Cafe\u{301} 🧑‍💻";
        assert_eq!(&text[word_at(text, 6)], "Cafe\u{301}");
        assert_eq!(&text[word_at(text, text.len())], "🧑‍💻");
        assert_eq!(word_at("", 0), 0..0);
    }
}
