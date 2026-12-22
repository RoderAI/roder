//! Drag a sidebar row onto a pane to open it in a split.
use super::*;
use crate::theme::ChromeColors;
use sidebar::{Bookmark, Moving, ThreadKey};

const GROUP: &str = "pane-drop";

impl Workspace {
    fn moving_tab(&self, project: usize, moving: &Moving) -> Option<usize> {
        moving.tab.or_else(|| {
            let (backend, thread) = moving.key.as_ref()?.pair();
            self.tabs
                .iter()
                .find(|t| {
                    t.project_id == project
                        && t.saved
                            .as_ref()
                            .is_some_and(|s| s.backend == backend && s.thread == thread)
                })
                .map(|t| t.id)
        })
    }

    pub(super) fn with_row_drop(
        &self,
        grid: Div,
        project: usize,
        panes: Vec<(usize, Rect)>,
        colors: ChromeColors,
        cx: &Context<Self>,
    ) -> Div {
        let highlight = self.drop_split.and_then(|(target, side)| {
            let (_, rect) = panes.iter().find(|(id, _)| *id == target)?;
            Some(rect.half(side))
        });
        let grid = grid.on_drag_move(cx.listener(
            move |app, event: &DragMoveEvent<Moving>, _, cx| {
                let position = event.event.position - event.bounds.origin;
                let (x, y) = (position.x.into(), position.y.into());
                let scope = cx.entity_id();
                let moving = event.drag(cx);
                let target = (moving.workspace == scope && moving.project == project)
                    .then(|| {
                        let moved = app.moving_tab(project, moving);
                        panes
                            .iter()
                            .filter(|(id, _)| Some(*id) != moved)
                            .find_map(|(id, rect)| Some((*id, rect.side(x, y)?)))
                    })
                    .flatten();
                if app.drop_split != target {
                    app.drop_split = target;
                    cx.notify();
                }
            },
        ));
        let Some(rect) = highlight else {
            return grid;
        };
        // Cover the grid so a terminal or scrollbar cannot take the drop. The
        // floating sidebar stays above it and hides the highlight while hovered.
        grid.child(
            div()
                .group(GROUP)
                .absolute()
                .inset_0()
                .occlude()
                .on_drop(cx.listener(|app, moving: &Moving, w, cx| {
                    app.drop_row(moving, w, cx);
                }))
                .child(
                    div()
                        .absolute()
                        .left(px(rect.x))
                        .top(px(rect.y))
                        .w(px(rect.width))
                        .h(px(rect.height))
                        .rounded(px(9.))
                        .group_drag_over::<Moving>(GROUP, move |d| {
                            d.bg(colors.ink.opacity(0.1))
                                .border_2()
                                .border_color(colors.ink.opacity(0.65))
                        }),
                ),
        )
    }

    fn drop_row(&mut self, moving: &Moving, w: &mut Window, cx: &mut Context<Self>) {
        let Some((target, side)) = self.drop_split.take() else {
            return;
        };
        cx.notify();
        let project = self.active_project_id();
        if project != moving.project {
            return;
        }
        // The row may have been closed or opened since the drag started.
        let open = self.moving_tab(project, moving);
        if open.is_some_and(|id| !self.tabs.iter().any(|t| t.id == id)) {
            return;
        }
        // A thread from history takes the next ID when it opens below.
        let id = open.unwrap_or(self.next_id);
        let p = self.project_mut(project);
        if !p.panes.dock(id, target, side) {
            return;
        }
        p.zoomed = false;
        if open.is_some() {
            self.open_thread_row(id, w, cx);
        } else if let Some(key) = &moving.key {
            let thread = Bookmark {
                key: ThreadKey::clone(key),
                title: moving.title.clone(),
            }
            .thread();
            self.open_history_thread(project, &thread, w, cx);
        }
    }
}
