use super::*;
use roder_tui::NativeThread;

#[cfg(test)]
mod tests;

/// Project IDs survive moves. Each project remembers its last active conversation.
pub(super) struct Project {
    pub git_busy: bool,
    pub home: project_home::Home,
    pub id: usize,
    pub target: Target,
    pub bookmarked: bool,
    pub selected: usize,
    pub panes: PaneLayout,
    pub zoomed: bool,
    pub history: Arc<[NativeThread]>,
    pub history_owner: usize,
    pub loading: bool,
    pub error: Option<String>,
    pub scroll: UniformListScrollHandle,
    pub rows: sidebar::RowCache,
}

impl Project {
    fn new(id: usize, target: Target, bookmarked: bool) -> Self {
        Self {
            home: Default::default(),
            git_busy: false,
            id,
            bookmarked,
            target,
            selected: 0,
            panes: PaneLayout::Leaf(0),
            zoomed: false,
            history: Default::default(),
            history_owner: 0,
            loading: false,
            error: None,
            scroll: Default::default(),
            rows: Default::default(),
        }
    }

    fn ordered_snapshot(
        projects: &[Self],
        open: &[Tab],
        current: usize,
    ) -> (Vec<SavedTab>, usize, Vec<PaneLayout>) {
        let mut panes = Vec::new();
        let mut tabs = Vec::new();
        let mut active = 0;
        for project in projects {
            if project.is_split() {
                let indices = open
                    .iter()
                    .filter(|tab| tab.project_id == project.id && tab.saved.is_some())
                    .enumerate()
                    .map(|(i, tab)| (tab.id, tabs.len() + i))
                    .collect::<std::collections::HashMap<_, _>>();
                if let Some(layout @ PaneLayout::Pair { .. }) =
                    project.panes.remap(|id| indices.get(&id).copied())
                {
                    panes.push(layout);
                }
            }
            let group = project.snapshot(open);
            if project.id == current && !group.is_empty() {
                active = tabs.len() + group.iter().position(|tab| tab.selected).unwrap_or(0);
            }
            tabs.extend(group);
        }
        (tabs, active, panes)
    }

    pub fn label(&self) -> String {
        self.target.label()
    }

    pub fn tab_label(&self, projects: &[Project]) -> String {
        if let Target::Local(path) = &self.target
            && projects.iter().any(|p| p.id != self.id && matches!(&p.target, Target::Local(other) if other.file_name() == path.file_name()))
            && let Some(parent) = path.parent().and_then(|p| p.file_name())
        {
            return format!("{} · {}",self.label(),parent.to_string_lossy());
        }
        self.label()
    }

    pub fn detail(&self) -> String {
        self.target.detail()
    }

    fn snapshot(&self, tabs: &[Tab]) -> Vec<SavedTab> {
        tabs.iter()
            .filter(|t| t.project_id == self.id)
            .filter_map(|t| {
                let mut saved = t.saved.clone()?;
                saved.selected = t.id == self.selected;
                if let Target::Local(path) = &self.target {
                    saved.folder = Some(path.clone());
                }
                Some(saved)
            })
            .collect()
    }
}

impl Workspace {
    pub(super) fn active_project_id(&self) -> usize {
        self.tabs
            .iter()
            .find(|t| t.id == self.active)
            .map_or(0, |t| t.project_id)
    }

    pub(super) fn project_mut(&mut self, id: usize) -> &mut Project {
        self.projects
            .iter_mut()
            .find(|p| p.id == id)
            .expect("attached project")
    }

    pub(super) fn project_for(&mut self, target: Target) -> usize {
        if let Some(project) = self.projects.iter().find(|p| p.target == target) {
            return project.id;
        }
        let id = self.next_id;
        let bookmarked = self.bookmarks.contains(&target);
        self.projects.push(Project::new(id, target, bookmarked));
        id
    }

    pub(super) fn persist(&self) {
        if let Err(e) = self.save_session() {
            eprintln!("Save Flash session: {e}");
        }
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    pub(crate) fn prepare_reload(&self) -> anyhow::Result<bool> {
        // PTYs and recordings belong to this client. A partial snapshot
        // would also drop tabs still attaching or edits not yet committed.
        if self.recording.is_some()
            || self.setup.is_some()
            || self.switcher.is_some()
            || self.composition.is_some()
            || self.resizing.is_some()
            || self.moving_pane.is_some()
            || self.tabs.is_empty()
            || self.tabs.iter().any(|tab| {
                matches!(tab.content, super::Content::Terminal { .. })
                    || tab.saved.is_none()
                    || tab.restoring_draft
                    || tab.frame.as_ref().is_none_or(|f| f.queue_edit.is_some())
            })
        {
            return Ok(false);
        }
        self.save_session()?;
        Ok(true)
    }

    fn save_session(&self) -> anyhow::Result<()> {
        // Preserve the last snapshot on window close. Reopening reattaches to
        // the daemon with its original selection and any unsent drafts.
        let (tabs, active, panes) =
            Project::ordered_snapshot(&self.projects, &self.tabs, self.active_project_id());
        if tabs.is_empty() {
            return Ok(());
        }
        let session = SavedSession {
            tabs,
            active,
            panes,
            hosts: self.hosts.clone(),
            open_sidebars: self.open_sidebars.clone(),
            closed: self.closed.clone(),
            drafts: self.drafts.clone(),
        };
        session.save(&self.dir)
    }

    pub(super) fn open_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.switcher = None;
        let paths = self.pick_paths(crate::path_picker::Purpose::Projects, cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(paths) = paths.await {
                let _ = this.update_in(cx, |app, window, cx| {
                    for path in paths {
                        app.open_project(Target::local(path), window, cx);
                    }
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub(super) fn open_project(&mut self, target: Target, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.projects.iter().find(|p| p.target == target) {
            self.activate_project(p.id, w, cx);
            return;
        }
        let project = self.project_for(target.clone());
        let mut reopen = Vec::new();
        self.closed.retain(|saved| {
            if saved.target(&self.launch) != target {
                return true;
            }
            reopen.push(saved.clone());
            false
        });
        if reopen.is_empty() {
            self.add(project, None, w, cx);
        } else {
            let mut selected = self.next_id;
            for tab in reopen {
                if tab.selected {
                    selected = self.next_id;
                }
                self.add(project, Some(tab), w, cx);
            }
            self.activate(selected, w, cx);
        }
    }

    pub(super) fn reload_bookmarks(&mut self) {
        if let Ok(saved) = session::bookmarks(self.dir.parent().unwrap()) {
            for project in &mut self.projects {
                project.bookmarked = saved.contains(&project.target);
            }
            self.bookmarks = saved;
        }
    }

    pub(super) fn toggle_bookmark(&mut self, id: usize, cx: &mut Context<Self>) {
        if let Some(p) = self.projects.iter().find(|p| p.id == id) {
            self.set_bookmark(p.target.clone(), !p.bookmarked, cx);
        }
    }

    pub(super) fn set_bookmark(&mut self, target: Target, enabled: bool, cx: &mut Context<Self>) {
        match session::set_bookmark(self.dir.parent().unwrap(), target, enabled) {
            Ok(saved) => {
                for project in &mut self.projects {
                    project.bookmarked = saved.contains(&project.target);
                }
                self.bookmarks = saved;
                cx.notify();
            }
            Err(err) => eprintln!("Save Flash bookmarks: {err}"),
        }
    }

    pub(super) fn reveal_selection(&self) {
        let id = self.active_project_id();
        if let Some(index) = self.projects.iter().position(|p| p.id == id) {
            self.tab_scroll.scroll_to_item(index);
            self.reveal_thread(&self.projects[index], self.active);
        }
    }

    pub(super) fn select_thread(&mut self, id: usize) {
        let previous_project = self.active_project_id();
        let changed = self.active != id;
        self.resizing = None;
        self.moving_pane = None;
        self.prefix = None;
        self.sidebar_cursor = None;
        self.project_menu = None;
        self.plan_open = false;
        self.sidebar_peek = Default::default();
        if changed {
            self.details_tab = None;
            self.cancel_history_jump();
            self.leave_tab();
        }
        self.active = id;
        self.selection.clear();
        self.composition = None;
        self.layout.take();
        self.switcher = None;
        let project = self.active_project_id();
        if previous_project != project {
            self.sidebar_slide = None;
            self.sidebar_visible = !self.sidebar_compact && self.sidebar_docked_for(project);
        }
        if project != 0 {
            self.project_mut(project).select_pane(id);
            self.reveal_selection();
            if changed {
                self.refresh_visible_history();
            }
        }
    }

    pub(super) fn activate(&mut self, id: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.iter().any(|t| t.id == id) {
            self.select_thread(id);
            self.persist();
            w.focus(&self.focus, cx);
            cx.notify();
        }
    }

    pub(super) fn activate_project(&mut self, id: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.projects.iter().find(|p| p.id == id) {
            self.activate(p.selected, w, cx);
        }
    }

    pub(super) fn adjacent(&mut self, step: isize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self
            .projects
            .iter()
            .position(|p| p.id == self.active_project_id())
        {
            let index = (i as isize + step).rem_euclid(self.projects.len() as isize) as usize;
            self.activate_project(self.projects[index].id, w, cx);
        }
    }

    pub(super) fn adjacent_thread(&mut self, step: isize, w: &mut Window, cx: &mut Context<Self>) {
        let project = self.active_project_id();
        let ids = self.ordered_open_threads(project);
        if let Some(i) = ids.iter().position(|id| *id == self.active) {
            self.activate(
                ids[(i as isize + step).rem_euclid(ids.len() as isize) as usize],
                w,
                cx,
            );
        }
    }

    pub(super) fn move_project(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if reorder(&mut self.projects, from, to) {
            self.reveal_selection();
            self.persist();
            cx.notify();
        }
    }

    pub(super) fn new_tab(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let project = self.active_project_id();
        if project != 0 {
            self.switcher = None;
            self.add(project, None, w, cx);
        }
    }

    pub(super) fn remove(&mut self, id: usize) {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        let project_id = self.tabs[index].project_id;
        let order = self.ordered_open_threads(project_id);
        let next = order
            .iter()
            .position(|&tab| tab == id)
            .and_then(|i| order.get(i + 1).or_else(|| order[..i].last()))
            .copied();
        let Some(next) = next else {
            self.detach_project(project_id);
            return;
        };
        self.sidebar_cursor = None;
        let next = self.project_mut(project_id).remove_pane(id).unwrap_or(next);
        let removed = self.tabs.remove(index);
        if let Some(mut saved) = removed.saved.filter(SavedTab::has_draft)
            && !self.tabs.iter().any(|t| {
                t.project_id == project_id
                    && t.saved
                        .as_ref()
                        .is_some_and(|s| s.thread == saved.thread && s.backend == saved.backend)
            })
        {
            let target = &self
                .projects
                .iter()
                .find(|p| p.id == project_id)
                .expect("attached project")
                .target;
            if let Target::Local(path) = target {
                saved.folder = Some(path.clone());
            }
            take_draft(&mut self.drafts, target, &saved.backend, &saved.thread);
            self.drafts.push(saved);
        }
        if id == self.active {
            self.select_thread(next);
        } else if self.project_mut(project_id).selected == id {
            self.project_mut(project_id).select_pane(next);
        } else if self.active_project_id() == project_id {
            self.refresh_history();
        }
        self.persist();
    }

    pub(super) fn close_project(&mut self, id: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.detach_project(id);
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn detach_project(&mut self, id: usize) {
        let Some(index) = self.projects.iter().position(|p| p.id == id) else {
            return;
        };
        let active = self.active_project_id() == id;
        let project = self.projects.remove(index);
        let tabs = project.snapshot(&self.tabs);
        if project.bookmarked
            || tabs
                .iter()
                .any(|t| !t.draft.is_empty() || !t.images.is_empty())
        {
            self.closed.extend(tabs);
        }
        self.tabs.retain(|t| t.project_id != id);
        if active {
            let next = self
                .projects
                .get(index)
                .or(self.projects.last())
                .map_or(0, |p| p.selected);
            self.select_thread(next);
        }
        self.persist();
    }
}

pub(super) fn take_draft(
    drafts: &mut Vec<SavedTab>,
    target: &Target,
    backend: &str,
    thread: &str,
) -> Option<SavedTab> {
    let index = drafts
        .iter()
        .position(|s| s.backend == backend && s.thread == thread && s.belongs_to(target))?;
    Some(drafts.remove(index))
}

fn reorder(projects: &mut Vec<Project>, from: usize, to: usize) -> bool {
    let index = |id| projects.iter().position(|p| p.id == id);
    let (Some(from), Some(to)) = (index(from), index(to)) else {
        return false;
    };
    if from == to {
        return false;
    }
    let moving = projects.remove(from);
    projects.insert(to, moving);
    true
}
