use super::*;
impl Workspace {
    pub(super) fn key_down(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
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
                digit if digit.len() == 1 && digit.as_bytes()[0].is_ascii_digit() => {
                    if let Some(tab) = digit
                        .parse::<usize>()
                        .ok()
                        .and_then(|n| n.checked_sub(1))
                        .and_then(|i| self.tabs.get(i))
                    {
                        self.active = tab.id;
                        self.selection.clear();
                        self.composition = None;
                        self.persist();
                        cx.notify();
                    }
                    return;
                }
                "o" => {
                    self.open_folder(cx);
                    return;
                }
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
                "t" => {
                    self.add(None, w, cx);
                    return;
                }
                "w" => {
                    self.remove(self.active);
                    cx.notify();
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
