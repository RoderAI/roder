use super::*;
const PREFIX_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);
impl Workspace {
    pub(super) fn navigation(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let m = k.modifiers;
        let key = k.key.as_str();
        if key == "escape" && self.details_tab.take().is_some() {
            cx.notify();
            return true;
        }
        if self.plan_open && key == "escape" {
            self.close_plan(cx);
            return true;
        }
        if cfg!(target_os = "macos")
            && key == "t"
            && m.control
            && !m.platform
            && !m.alt
            && !m.shift
            && self.switcher.is_none()
            && !self.compact_threads()
            && self
                .active_plan()
                .is_some_and(|f| f.panel.is_none() && f.palette.is_none())
        {
            self.plan_open = !self.plan_open;
            cx.notify();
            return true;
        }
        let pane_modifier = m.platform && m.control;
        let prefix = self
            .prefix
            .take()
            .is_some_and(|start| start.elapsed() < PREFIX_TIMEOUT);
        if prefix {
            cx.notify();
            if key == "escape" {
                return true;
            }
        }
        // Cancelling a drag must not also interrupt the running turn.
        if key == "escape" && self.moving_pane.is_some() {
            self.moving_pane = None;
            cx.notify();
            return true;
        }
        if key == "escape" && cx.stop_active_drag(w) {
            return true;
        }
        if key == "escape" && self.sidebar_peek.captures_escape() {
            self.slide_peek_out(cx);
            return true;
        }
        if key == "p" && m.control && !m.platform && !m.alt && !m.shift && !prefix {
            self.open_active_threads(w, cx);
            return true;
        }
        if key == "m"
            && m.control
            && !m.platform
            && !m.alt
            && !m.shift
            && !prefix
            && self.switcher.is_none()
            && let Some(frame) = self
                .tabs
                .iter()
                .find(|t| t.id == self.active)
                .and_then(|t| t.frame.as_deref())
                .filter(|f| f.panel.is_none())
        {
            let input = if frame.composer_picker() == Some("models") {
                NativeInput::ClosePicker
            } else {
                NativeInput::Models
            };
            self.hide_compact_sidebar(w, cx);
            w.focus(&self.focus, cx);
            self.send(input);
            return true;
        }
        if m.control && m.shift && key == "k" && self.switcher.is_none() {
            self.send(NativeInput::Commands);
            return true;
        }
        if (m.platform || (m.control && !m.shift && !m.alt)) && key == "k" {
            self.open_switcher(w, cx);
            return true;
        }
        if m.secondary(cx) && key == "b" && !m.shift && !m.alt && !pane_modifier {
            self.toggle_sidebar(w, cx);
            return true;
        }
        if self.switcher.is_some() {
            return false;
        }
        if m.secondary(cx) && !pane_modifier && !prefix {
            let jump = match key {
                "up" if m.shift && !m.alt => Some(sidebar::BookmarkJump::Previous),
                "down" if m.shift && !m.alt => Some(sidebar::BookmarkJump::Next),
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" if m.alt && !m.shift => Some(
                    sidebar::BookmarkJump::Index((key.as_bytes()[0] - b'1') as usize),
                ),
                _ => None,
            };
            if let Some(jump) = jump {
                self.jump_bookmark(jump, w, cx);
                return true;
            }
        }
        if self.compact_threads() && key == "f6" {
            self.toggle_sidebar(w, cx);
            w.focus_next(cx);
            return true;
        }
        if self.compact_threads()
            && matches!(key, "escape" | "up" | "down" | "enter" | "space" | "tab")
            && !m.control
            && !m.platform
        {
            self.compact_thread_key(k, w, cx);
            return true;
        }
        if key == "f6" && m == Modifiers::default() && self.editor().is_some() {
            if self.focus.is_focused(w) {
                w.focus_next(cx);
            } else {
                w.focus(&self.focus, cx);
            }
            return true;
        }
        if prefix && m == Modifiers::default() {
            match key {
                "n" => self.adjacent(1, w, cx),
                "p" => self.adjacent(-1, w, cx),
                "c" => self.new_tab(w, cx),
                _ => return false,
            }
        } else if m.control && key == "a" && (cfg!(target_os = "macos") || m.shift) {
            let start = std::time::Instant::now();
            self.prefix = Some(start);
            cx.notify();
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PREFIX_TIMEOUT).await;
                let _ = this.update(cx, |app, cx| {
                    if app.prefix == Some(start) {
                        app.prefix = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        } else if m.control && key == "tab" {
            self.adjacent(if m.shift { -1 } else { 1 }, w, cx);
        } else if m.secondary(cx) {
            match key {
                "t" => {
                    self.hide_compact_sidebar(w, cx);
                    self.new_tab(w, cx);
                }
                "u" if m.shift => {
                    if let Some((tab, _)) = self.alert_target(None) {
                        self.open_thread_row(tab.id, w, cx);
                    }
                }
                "b" if m.shift && !m.alt && !pane_modifier => {
                    self.toggle_bookmark(self.active_project_id(), cx)
                }
                "b" if m.alt && !m.shift && !pane_modifier => {
                    self.toggle_active_thread_bookmark(cx)
                }
                "d" if !m.alt && !pane_modifier => {
                    let direction = if m.shift {
                        panes::Split::Down
                    } else {
                        panes::Split::Right
                    };
                    self.split_pane(direction, w, cx);
                }
                "enter" if m.platform && !m.shift && !m.alt && !m.control => {
                    if self.compact_threads() || self.composition.is_some() {
                        return false;
                    }
                    let Some(turn) = self.editor().and_then(|f| f.active_turn.clone()) else {
                        return false;
                    };
                    self.send(NativeInput::SteerComposer(turn));
                }
                "enter" if m.shift && !m.alt && !pane_modifier => {
                    self.hide_compact_sidebar(w, cx);
                    self.zoom_pane(w, cx);
                }
                "left" | "right" | "up" | "down" if pane_modifier && !m.shift && !m.alt => {
                    self.hide_compact_sidebar(w, cx);
                    self.focus_pane(key, w, cx);
                }
                "w" if m.shift => self.close_project(self.active_project_id(), w, cx),
                "w" => {
                    self.remove(self.active);
                    w.focus(&self.focus, cx);
                    cx.notify();
                }
                "[" | "]" | "{" | "}" => {
                    let step = if matches!(key, "[" | "{") { -1 } else { 1 };
                    // macOS GPUI folds Shift into punctuation, yielding braces.
                    let thread = m.shift || matches!(key, "{" | "}");
                    if m.alt && thread {
                        self.move_active_thread(step, cx);
                    } else if m.alt {
                        self.move_active_project(step, cx);
                    } else if thread {
                        self.adjacent_thread(step, w, cx);
                    } else {
                        self.adjacent(step, w, cx);
                    }
                }
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => {
                    let n = (key.as_bytes()[0] - b'1') as usize;
                    let tab = if n == 8 {
                        self.projects.last()
                    } else {
                        self.projects.get(n)
                    };
                    if let Some(t) = tab {
                        self.activate_project(t.id, w, cx);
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
        if self.switcher.is_none()
            && !self.compact_threads()
            && k.modifiers.control
            && !k.modifiers.platform
            && !k.modifiers.alt
            && matches!(k.key.as_str(), "`" | "grave" | "~")
        {
            self.new_terminal(k.modifiers.shift.then_some(panes::Split::Right), w, cx);
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if self
            .tabs
            .iter()
            .any(|t| t.id == self.active && matches!(&t.content, Content::Terminal { view, .. } if view.read(cx).focus.is_focused(w)))
            && !k.modifiers.platform
        {
            if k.modifiers.control && k.modifiers.shift && k.key == "p" {
                self.open_active_threads(w, cx);
                cx.stop_propagation();
                w.prevent_default();
            }
            return;
        }
        // Workspace shortcuts work in the drawer. Other keys cannot reach the
        // covered composer, even when no drawer action is bound to the key.
        if self.navigation(k, w, cx) || self.compact_threads() {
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
        if self.history_key(k, cx) || self.effort_key(&k.key, cx) {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if k.modifiers.secondary(cx) {
            match k.key.as_str() {
                "a" if self.model_query().is_some() => {
                    self.send(NativeInput::SelectModelQuery(true));
                    cx.stop_propagation();
                    w.prevent_default();
                    return;
                }
                "a" => {
                    self.selection.clear();
                    self.send(NativeInput::SelectComposer);
                    return;
                }
                "c" if let Some(text) = self.editor().and_then(|f| {
                    let tab = self.tabs.iter().find(|t| t.id == self.active)?;
                    self.selection
                        .copy(&f.messages, |i| tab.history.visible_index(i).is_some())
                }) =>
                {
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
                "v" if let Some(item) = cx.read_from_clipboard() => {
                    if self.editor().is_some() {
                        self.selection.clear();
                        for input in crate::clipboard::paste(item) {
                            self.send(input);
                        }
                    } else if let Some(text) = item.text() {
                        self.event(Event::Paste(text));
                    }
                    cx.stop_propagation();
                    w.prevent_default();
                    return;
                }
                _ => {}
            }
        }
        if let Some(event) = input::key(k, KeyEventKind::Press) {
            // Some layouts produce @ or $ with Option. Let the text input
            // handler commit those characters instead of sending Alt shortcuts.
            if matches!(&event, Event::Key(e) if matches!(e.code,crossterm::event::KeyCode::Char(_)))
                && !k.modifiers.control
                && !k.modifiers.platform
                && (!k.modifiers.alt || matches!(k.key_char.as_deref(), Some("@" | "$")))
            {
                return;
            }
            if self.editor().is_some() {
                self.selection.clear();
            }
            self.event(event);
            cx.stop_propagation();
            w.prevent_default();
        }
    }
}
