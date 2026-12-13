use super::layout::Row;
use super::*;

// The temporary narrow-window drawer has its own focus and never changes
// whether the thread list should be docked in a wide window.
impl Workspace {
    pub(in crate::workspace) fn compact_threads(&self) -> bool {
        self.sidebar_compact && self.sidebar_visible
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
        if key.modifiers.platform && key.key == "t" {
            self.toggle_sidebar(window, cx);
            self.new_tab(window, cx);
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
