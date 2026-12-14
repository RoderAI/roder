use super::layout::Row;
use super::*;

// The temporary narrow-window drawer has its own focus and never changes
// whether the thread list should be docked in a wide window.
impl Workspace {
    pub(in crate::workspace) fn compact_threads(&self) -> bool {
        self.sidebar_compact && self.sidebar_visible
    }

    pub(super) fn sidebar_key_down(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let k = &e.keystroke;
        let m = k.modifiers;
        if m.platform || m.control || m.alt {
            return;
        }
        match k.key.as_str() {
            "f10" if m.shift => self.compact_thread_key(k, window, cx),
            // The drawer traps focus and handles navigation in Workspace::navigation.
            _ if self.compact_threads() => return,
            "up" | "down" | "enter" | "space" => self.compact_thread_key(k, window, cx),
            "tab" if m.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "escape" | "f6" => window.focus(&self.focus, cx),
            _ => {}
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    pub(in crate::workspace) fn compact_thread_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if key.key == "escape" {
            self.toggle_sidebar(window, cx);
            return;
        }
        let Some(project) = self
            .projects
            .iter()
            .find(|p| p.id == self.active_project_id())
        else {
            return;
        };
        let rows = self.thread_rows(project);
        let Some(cursor) = self
            .sidebar_cursor
            .filter(|i| *i < rows.len())
            .or_else(|| rows.iter().position(|r| *r == Row::Open(self.active)))
        else {
            return;
        };
        match key.key.as_str() {
            "f10" if key.modifiers.shift => {
                let row = rows[cursor];
                if let Some(key) = self.row_key(project, row)
                    && let Some(title) = self.row_title(project, row)
                {
                    let scroll = project.scroll.0.borrow().base_handle.clone();
                    let bounds = scroll.bounds();
                    let y = bounds.top() + scroll.offset().y + px(ROW * (cursor + 1) as f32);
                    let anchor = point(bounds.left(), y.clamp(bounds.top(), bounds.bottom()));
                    self.open_thread_menu(project.id, Bookmark { key, title }, anchor, cx);
                }
            }
            "up" | "down" | "tab" => {
                let reverse = key.key == "up" || (key.key == "tab" && key.modifiers.shift);
                let next = next_index(&rows, cursor, reverse);
                self.sidebar_cursor = Some(next);
                project.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
                cx.notify();
            }
            "enter" | "space" => match rows[cursor] {
                Row::Open(id) => self.open_thread_row(id, window, cx),
                Row::Recent(i) => {
                    self.open_history_thread(project.id, &project.history[i].clone(), window, cx)
                }
                Row::Saved(i) => {
                    let item = self.thread_layouts.get(&project.target).bookmarks[i].thread();
                    self.open_history_thread(project.id, &item, window, cx);
                }
                Row::Section(_) => {}
            },
            _ => {}
        }
    }
}

fn next_index(rows: &[Row], cursor: usize, reverse: bool) -> usize {
    let step = if reverse { rows.len() - 1 } else { 1 };
    let mut index = cursor;
    for _ in rows {
        index = (index + step) % rows.len();
        if !matches!(rows[index], Row::Section(_)) {
            break;
        }
    }
    index
}

#[cfg(test)]
mod tests {
    use super::{Row, next_index};

    #[test]
    fn drawer_keyboard_wraps_across_sections_without_selecting_headers() {
        let rows = [
            Row::Section("Bookmarked"),
            Row::Saved(0),
            Row::Section("Threads"),
            Row::Open(1),
            Row::Recent(0),
        ];
        assert_eq!(next_index(&rows, 1, false), 3);
        assert_eq!(next_index(&rows, 1, true), 4);
        assert_eq!(next_index(&rows, 4, false), 1);
    }
}
