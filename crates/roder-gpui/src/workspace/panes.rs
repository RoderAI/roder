//! A project's pane tree only owns positions. Controllers stay attached to
//! their threads when a pane is zoomed or replaced from the sidebar.
mod controls;
mod drag;
mod drop;
pub(super) mod layout;
mod render;
mod resize;

use super::*;
use layout::{Layout, Rect};
pub(super) use layout::{Side, Split};
pub(super) use resize::Resize;

impl Project {
    pub(super) fn is_split(&self) -> bool {
        matches!(self.panes, Layout::Pair { .. })
    }

    pub(super) fn select_pane(&mut self, id: usize) {
        // A thread already on screen keeps its position and takes focus.
        // Otherwise the new thread occupies just the focused pane.
        self.panes.replace(self.selected, id);
        self.selected = id;
    }

    pub(super) fn remove_pane(&mut self, id: usize) -> Option<usize> {
        let neighbor = self.panes.remove(id);
        if neighbor.is_some() {
            self.zoomed = false;
        }
        neighbor
    }
}

impl Workspace {
    pub(super) fn restore_panes(&mut self, layouts: &[Layout]) {
        for tree in layouts {
            let Some(project_id) = tree
                .ids()
                .first()
                .and_then(|&i| self.tabs.get(i))
                .map(|t| t.project_id)
            else {
                continue;
            };
            if let Some(layout @ Layout::Pair { .. }) = tree.remap(|index| {
                self.tabs
                    .get(index)
                    .filter(|tab| tab.project_id == project_id)
                    .map(|tab| tab.id)
            }) {
                let project = self.project_mut(project_id);
                if layout.contains(project.selected) {
                    project.panes = layout;
                }
            }
        }
    }

    pub(super) fn pane_visible(&self, id: usize) -> bool {
        id == self.active
            || self
                .projects
                .iter()
                .any(|p| p.selected == self.active && !p.zoomed && p.panes.contains(id))
    }

    pub(crate) fn focus_composer(&mut self, id: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.active != id {
            self.activate(id, w, cx);
        } else {
            w.focus(&self.focus, cx);
        }
    }

    pub(super) fn split_pane(&mut self, direction: Split, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .tabs
            .iter()
            .any(|t| t.id == self.active && t.is_terminal())
        {
            self.new_terminal(Some(direction), w, cx);
        } else {
            self.split_thread(None, direction, w, cx);
        }
    }

    pub(super) fn split_thread(
        &mut self,
        thread: Option<&roder_tui::NativeThread>,
        direction: Split,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let project = self.active_project_id();
        if project == 0 {
            return;
        }
        let attached = thread
            .and_then(|t| self.attached_thread(project, t))
            .map(|t| t.id);
        let active = self.active;
        let next = self.next_id;
        let p = self.project_mut(project);
        p.zoomed = false;
        let requested = attached.unwrap_or(next);
        let focus = p.panes.split_thread(active, requested, next, direction);
        if let Some(thread) = thread.filter(|_| focus == requested) {
            self.open_history_thread(project, thread, w, cx);
        } else {
            self.hide_compact_sidebar(w, cx);
            self.add(project, None, w, cx);
        }
    }

    pub(super) fn zoom_pane(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self
            .projects
            .iter_mut()
            .find(|p| p.selected == self.active && p.is_split())
        {
            p.zoomed = !p.zoomed;
            self.resizing = None;
            self.moving_pane = None;
            w.focus(&self.focus, cx);
            cx.notify();
        }
    }

    pub(super) fn focus_pane(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self
            .projects
            .iter()
            .find(|p| p.selected == self.active && p.is_split())
        else {
            return;
        };
        let size = w.viewport_size();
        let sidebar = if self.sidebar_visible && !self.sidebar_compact {
            sidebar::dock_width(w)
        } else {
            px(0.)
        };
        let (panes, _) = project.panes.geometry(
            (size.width - sidebar).into(),
            (size.height - px(crate::titlebar::HEIGHT)).into(),
        );
        if let Some(id) = neighbor(&panes, self.active, key) {
            self.activate(id, w, cx);
        }
    }
}

/// Prefer an adjacent pane intersecting the current pane's centerline.
fn neighbor(panes: &[(usize, Rect)], active: usize, key: &str) -> Option<usize> {
    let horizontal = matches!(key, "left" | "right");
    let forward = matches!(key, "right" | "down");
    let axes = |r: Rect| {
        if horizontal {
            (r.x, r.width, r.y, r.height)
        } else {
            (r.y, r.height, r.x, r.width)
        }
    };
    let (start, span, edge, length) = axes(panes.iter().find(|(id, _)| *id == active)?.1);
    let center = edge + length / 2.;
    panes
        .iter()
        .filter_map(|(id, r)| {
            let (x, w, y, h) = axes(*r);
            let distance = if forward {
                x - start - span
            } else {
                start - x - w
            };
            if distance < 0. || y >= edge + length || y + h <= edge {
                return None;
            }
            let offset = (center - center.clamp(y, y + h)).abs();
            Some((distance, offset, *id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
        .map(|(_, _, id)| id)
}

#[cfg(test)]
mod tests {
    use super::{Layout, Split, neighbor};

    #[test]
    fn focus_crosses_only_shared_sides_and_follows_the_nearest_pane() {
        let mut tree = Layout::Leaf(1);
        tree.split(1, 2, Split::Right);
        tree.split(2, 3, Split::Down);
        let (panes, _) = tree.geometry(1200., 800.);
        assert_eq!(neighbor(&panes, 1, "right"), Some(2));
        assert_eq!(neighbor(&panes, 2, "down"), Some(3));
        assert_eq!(neighbor(&panes, 3, "left"), Some(1));
        assert_eq!(neighbor(&panes, 3, "down"), None);
    }
}
