use super::layout::{Layout, Row, group_automations};
use super::*;
use std::rc::Rc;

impl Workspace {
    pub(in crate::workspace) fn matching_history(
        &self,
        p: &Project,
        query: &str,
    ) -> Vec<NativeThread> {
        let layout = self.thread_layouts.get(&p.target);
        self.thread_rows(p)
            .iter()
            .filter_map(|row| match *row {
                Row::Recent(i) => {
                    let item = &p.history[i];
                    let matches = item.title.to_lowercase().contains(query)
                        || item
                            .attention
                            .is_some_and(|a| Alert::Request(a).matches(query));
                    matches.then(|| item.clone())
                }
                Row::Saved(i) => {
                    let saved = &layout.bookmarks[i];
                    saved
                        .title
                        .to_lowercase()
                        .contains(query)
                        .then(|| saved.thread())
                }
                _ => None,
            })
            .take(32)
            .collect()
    }

    pub(super) fn thread_rows(&self, p: &Project) -> Rc<[Row]> {
        let rows = self.ordered_rows(p);
        let rows = if p.is_split() {
            p.rows.grouped(p.panes.ids(), rows)
        } else {
            rows
        };
        let rows = self.with_automations(p, rows);
        if p.home.manager.is_none() {
            return rows;
        }
        rows.iter()
            .copied()
            .filter(|row| match row {
                Row::Recent(i) => !p.history[*i].coordinator,
                Row::Open(id) => !self.tabs.iter().any(|t| t.id == *id && p.home.owns(t)),
                Row::Saved(i) => {
                    self.thread_layouts.get(&p.target).bookmarks[*i]
                        .key
                        .pair()
                        .1
                        != p.home.manager.as_deref().unwrap_or_default()
                }
                _ => true,
            })
            .collect()
    }

    fn with_automations(&self, p: &Project, rows: Rc<[Row]>) -> Rc<[Row]> {
        if p.history.iter().all(|t| t.automations.is_empty()) {
            return rows;
        }
        // Threads visible in a split stay under "Open panes".
        let panes = if p.is_split() { p.panes.ids() } else { vec![] };
        let automated = |row| {
            !matches!(row, Row::Open(id) if panes.contains(&id))
                && self
                    .row_key(p, row)
                    .is_some_and(|key| !self.automations(p, &key).is_empty())
        };
        if rows.iter().any(|&row| automated(row)) {
            group_automations(&rows, automated)
        } else {
            rows
        }
    }

    pub(in crate::workspace) fn automations<'a>(
        &self,
        p: &'a Project,
        key: &ThreadKey,
    ) -> &'a [roder_tui::NativeAutomation] {
        p.history
            .iter()
            .find(|t| (t.backend.as_str(), t.id.as_str()) == key.pair())
            .map_or(&[], |t| &t.automations)
    }

    fn ordered_rows(&self, p: &Project) -> Rc<[Row]> {
        let live = self
            .tabs
            .iter()
            .filter(|tab| tab.project_id == p.id)
            .map(|t| {
                // Only a chat that is still attaching has no key.
                let key = if t.is_terminal() {
                    Some(ThreadKey::new("terminal", &t.id.to_string()))
                } else {
                    ThreadKey::for_tab(t)
                };
                (t.id, key)
            })
            .collect();
        p.rows
            .rows(live, &p.history, self.thread_layouts.get(&p.target))
    }

    pub(in crate::workspace) fn ordered_open_threads(&self, id: usize) -> Vec<usize> {
        let Some(project) = self.projects.iter().find(|p| p.id == id) else {
            return Vec::new();
        };
        // Step through threads in the order the sidebar shows them.
        self.with_automations(project, self.ordered_rows(project))
            .iter()
            .filter_map(|row| match row {
                Row::Open(id) => Some(*id),
                _ => None,
            })
            .collect()
    }

    pub(in crate::workspace) fn reveal_thread(&self, project: &Project, id: usize) {
        if let Some(index) = self
            .thread_rows(project)
            .iter()
            .position(|row| *row == Row::Open(id))
        {
            project
                .scroll
                .scroll_to_item(index, ScrollStrategy::Nearest);
        }
    }

    /// Open threads already list the newest first. A manual order takes
    /// precedence over that, so a new thread has to join it at the top.
    pub(in crate::workspace) fn place_new_thread(
        &mut self,
        project: usize,
        key: ThreadKey,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = self.projects.iter().find(|p| p.id == project) else {
            return;
        };
        let mut layout = self.thread_layouts.get(&p.target).clone();
        if layout.place_first(&key) {
            self.save_thread_layout(project, layout, &key, cx);
        }
    }

    fn save_thread_layout(
        &mut self,
        project: usize,
        layout: Layout,
        key: &ThreadKey,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = self.projects.iter().find(|p| p.id == project) else {
            return;
        };
        if let Err(err) = self
            .thread_layouts
            .save(&self.dir, p.target.clone(), layout)
        {
            cx.defer(move |cx| {
                if let Some(window) = cx.active_window() {
                    let _ = window.update(cx, |_, w, cx| {
                        drop(w.prompt(
                            PromptLevel::Warning,
                            "Could not save thread layout",
                            Some(&err.to_string()),
                            &[PromptButton::ok("OK")],
                            cx,
                        ));
                    });
                }
            });
            return;
        }
        self.sidebar_cursor = None;
        p.rows.clear();
        if let Some(index) = self
            .thread_rows(p)
            .iter()
            .position(|row| self.row_key(p, *row).as_ref() == Some(key))
        {
            p.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    pub(super) fn row_key(&self, p: &Project, row: Row) -> Option<ThreadKey> {
        match row {
            Row::Open(id) => self
                .tabs
                .iter()
                .find(|t| t.id == id)
                .and_then(ThreadKey::for_tab),
            Row::Recent(i) => p.history.get(i).map(|t| ThreadKey::new(&t.backend, &t.id)),
            Row::Saved(i) => self
                .thread_layouts
                .get(&p.target)
                .bookmarks
                .get(i)
                .map(|b| b.key.clone()),
            Row::Section(_) => None,
        }
    }

    pub(super) fn row_title(&self, p: &Project, row: Row) -> Option<String> {
        match row {
            Row::Open(id) => self.tabs.iter().find(|t| t.id == id).map(Tab::title),
            Row::Recent(i) => p.history.get(i).map(|t| t.title.clone()),
            Row::Saved(i) => self
                .thread_layouts
                .get(&p.target)
                .bookmarks
                .get(i)
                .map(|b| b.title.clone()),
            Row::Section(_) => None,
        }
    }

    pub(in crate::workspace) fn thread_bookmarked(&self, project: usize, key: &ThreadKey) -> bool {
        self.projects
            .iter()
            .find(|p| p.id == project)
            .is_some_and(|p| self.thread_layouts.get(&p.target).bookmarked(key))
    }

    pub(in crate::workspace) fn toggle_active_thread_bookmark(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter().find(|t| t.id == self.active)
            && let Some(key) = ThreadKey::for_tab(tab)
        {
            self.toggle_thread_bookmark(
                tab.project_id,
                Bookmark {
                    key,
                    title: tab.title(),
                },
                cx,
            );
        }
    }

    pub(in crate::workspace) fn toggle_thread_bookmark(
        &mut self,
        project: usize,
        item: Bookmark,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = self.projects.iter().find(|p| p.id == project) else {
            return;
        };
        let mut layout = self.thread_layouts.get(&p.target).clone();
        let key = item.key.clone();
        layout.toggle(item);
        self.save_thread_layout(project, layout, &key, cx);
    }

    pub(in crate::workspace) fn move_active_thread(&mut self, step: isize, cx: &mut Context<Self>) {
        let project = self.active_project_id();
        let ids = self.ordered_open_threads(project);
        if let Some(index) = ids.iter().position(|&id| id == self.active)
            && let Some(target) = index.checked_add_signed(step).and_then(|i| ids.get(i))
            && let Some(from) = self
                .tabs
                .iter()
                .find(|t| t.id == self.active)
                .and_then(ThreadKey::for_tab)
            && let Some(to) = self
                .tabs
                .iter()
                .find(|t| t.id == *target)
                .and_then(ThreadKey::for_tab)
        {
            self.move_thread(project, &from, &to, cx);
        }
    }

    pub(super) fn move_thread(
        &mut self,
        project: usize,
        from: &ThreadKey,
        to: &ThreadKey,
        cx: &mut Context<Self>,
    ) {
        if self.active_project_id() != project || from == to {
            return;
        }
        let Some(p) = self.projects.iter().find(|p| p.id == project) else {
            return;
        };
        let mut layout = self.thread_layouts.get(&p.target).clone();
        let pinned: std::collections::HashSet<_> =
            layout.bookmarks.iter().map(|b| &b.key).collect();
        let mut regular = Vec::new();
        let mut title = None;
        for &row in self.ordered_rows(p).iter() {
            let Some(key) = self.row_key(p, row) else {
                continue;
            };
            if &key == from {
                title = self.row_title(p, row);
            }
            if !pinned.contains(&key) {
                regular.push(key);
            }
        }
        if let Some(title) = title
            && layout.move_to(
                Bookmark {
                    key: from.clone(),
                    title,
                },
                to,
                regular,
            )
        {
            self.save_thread_layout(project, layout, from, cx);
        }
    }
}
