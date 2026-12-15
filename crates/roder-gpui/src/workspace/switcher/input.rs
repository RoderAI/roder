//! Shared single-line editor for the command palette and thread names.
use super::*;

impl Switcher {
    pub(super) fn edit_key(&mut self, k: &Keystroke, cx: &mut Context<Workspace>) -> bool {
        match k.key.as_str() {
            "a" if k.modifiers.secondary(cx) => self.selection = 0..self.query.len(),
            "v" if k.modifiers.secondary(cx) => {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    self.replace(None, &text);
                }
            }
            "backspace" | "delete" => {
                if self.selection.is_empty() {
                    if k.key == "backspace" {
                        self.selection.start = self.query[..self.selection.start]
                            .char_indices()
                            .next_back()
                            .map_or(0, |(i, _)| i);
                    } else {
                        self.selection.end += self.query[self.selection.end..]
                            .chars()
                            .next()
                            .map_or(0, char::len_utf8);
                    }
                }
                self.replace(None, "");
            }
            "left" | "right" => {
                let pos = if k.key == "left" {
                    self.query[..self.selection.start]
                        .char_indices()
                        .next_back()
                        .map_or(0, |(i, _)| i)
                } else {
                    self.selection.end
                        + self.query[self.selection.end..]
                            .chars()
                            .next()
                            .map_or(0, char::len_utf8)
                };
                self.selection = pos..pos;
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(crate) fn replace(&mut self, range: Option<Range<usize>>, text: &str) {
        if let Page::Thread(dialog) = &self.page
            && !dialog.editing()
        {
            return;
        }
        let range = range.unwrap_or_else(|| self.selection.clone());
        if self.query.get(range.clone()).is_none() {
            return;
        }
        let goal = matches!(self.page, Page::Goal(_));
        let text: String = text
            .chars()
            .filter(|c| !c.is_control() || (goal && *c == '\n'))
            .collect();
        self.query.replace_range(range.clone(), &text);
        self.folder_error = None;
        let cursor = range.start + text.len();
        self.selection = cursor..cursor;
        if !goal {
            self.highlight(0);
            self.scroll.scroll_to_item(0);
        }
    }
}

impl Workspace {
    pub(super) fn switcher_field(
        &self,
        s: &Switcher,
        label: &'static str,
        focused: bool,
        c: crate::theme::ChromeColors,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (text, selection, _) = self.document();
        // Keep the insertion point visible while editing a long folder path or thread name.
        s.input_scroll
            .scroll_to_item(1 + usize::from(!selection.is_empty()));
        let field = div()
            .id("switch-input")
            .min_w_0()
            .overflow_x_scroll()
            .track_scroll(&s.input_scroll)
            .whitespace_nowrap()
            .flex()
            .items_center()
            .child(div().flex_none().child(text[..selection.start].to_owned()))
            .when(!selection.is_empty(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .when(focused, |d| d.bg(c.selected).text_color(c.selected_ink))
                        .child(text[selection.clone()].to_owned()),
                )
            })
            .when(focused, |d| {
                d.child(
                    div()
                        .flex_none()
                        .w(px(1.))
                        .h(px(17.))
                        .bg(c.ink)
                        .child(self.text_input_handler(cx).size_full()),
                )
            })
            .child(div().flex_none().child(text[selection.end..].to_owned()))
            .when(text.is_empty(), |d| {
                d.child(div().text_color(c.muted).child(label))
            });
        div()
            .id("switch-query")
            .flex_none()
            .overflow_hidden()
            .role(Role::TextInput)
            .when(focused, |d| d.track_focus(&self.focus))
            .aria_label(if matches!(s.page, Page::Ssh) {
                "SSH destination"
            } else {
                label
            })
            .aria_value(text)
            .flex()
            .items_center()
            .when(!matches!(s.page, Page::Thread(_) | Page::Canvas(..)), |d| {
                d.child(crate::icons::Icon::Search.draw(c.muted))
            })
            .child(field)
    }
}
