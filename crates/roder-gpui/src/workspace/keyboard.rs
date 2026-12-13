use super::*;
impl Workspace {
    fn navigation(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = k.modifiers;
        let key = k.key.as_str();
        if m.platform && key == "k" {
            self.open_switcher(w, cx);
            return true;
        }
        if self.switcher.is_some() {
            return false;
        }
        if key == "f6" && m == Modifiers::default() && self.editor().is_some() {
            if self.focus.is_focused(w) {
                w.focus_next(cx);
            } else {
                w.focus(&self.focus, cx);
            }
            return true;
        }
        if self.prefix {
            self.prefix = false;
            match key {
                "n" => self.adjacent(1, w, cx),
                "p" => self.adjacent(-1, w, cx),
                "c" => self.new_tab(w, cx),
                _ => return false,
            }
        } else if m.control && key == "a" {
            self.prefix = true;
        } else if m.control && key == "tab" {
            self.adjacent(if m.shift { -1 } else { 1 }, w, cx);
        } else if m.platform {
            match key {
                "t" => self.new_tab(w, cx),
                "w" => {
                    self.remove(self.active);
                    cx.notify();
                }
                "[" | "{" => self.adjacent(-1, w, cx),
                "]" | "}" => self.adjacent(1, w, cx),
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => {
                    let n = (key.as_bytes()[0] - b'1') as usize;
                    let tab = if n == 8 {
                        self.tabs.last()
                    } else {
                        self.tabs.get(n)
                    };
                    if let Some(t) = tab {
                        self.activate(t.id, w, cx);
                    }
                }
                _ => return false,
            }
        } else {
            return false;
        }
        true
    }
    pub(super) fn key_down(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if self.navigation(k, w, cx) {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if self.switcher.is_some() {
            if self.switcher_key(k, w, cx) {
                cx.stop_propagation();
                w.prevent_default();
            }
            return;
        }
        if self.effort_key(&k.key, cx) {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if k.key == "enter"
            && k.modifiers == Modifiers::default()
            && self
                .editor()
                .is_some_and(|f| f.working && f.suggestions.is_empty() && f.mentions.is_empty())
        {
            self.send(NativeInput::QueueComposer);
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if k.modifiers.platform {
            match k.key.as_str() {
                "a" => {
                    self.send(NativeInput::SelectComposer);
                    return;
                }
                "c" if let Some(text) = self.selection.copy() => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    return;
                }
                "c" | "x" => {
                    if let Some(f) = self
                        .tabs
                        .iter()
                        .find(|t| t.id == self.active)
                        .and_then(|t| t.frame.as_deref())
                        && f.panel.is_none()
                        && f.palette.is_none()
                        && let Some((a, b)) = f.selection
                    {
                        let text = &f.composer[crate::composer::byte_offset(&f.composer, a)
                            ..crate::composer::byte_offset(&f.composer, b)];
                        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
                        if k.key == "x" {
                            self.event(Event::Key(crossterm::event::KeyEvent::new(
                                crossterm::event::KeyCode::Backspace,
                                crossterm::event::KeyModifiers::NONE,
                            )));
                        }
                    }
                    return;
                }
                "v" if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) => {
                    self.event(Event::Paste(text));
                    return;
                }
                _ => {}
            }
        }
        if let Some(event) = input::key(k, KeyEventKind::Press) {
            if matches!(&event, Event::Key(e) if matches!(e.code,crossterm::event::KeyCode::Char(_)))
                && !k.modifiers.control
                && !k.modifiers.platform
                && !k.modifiers.alt
            {
                return;
            }
            self.event(event);
            cx.stop_propagation();
            w.prevent_default();
        }
    }
}
