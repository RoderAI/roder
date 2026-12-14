use super::*;
use std::ops::Range;

mod boat;
mod checkout;
mod folders;
mod remote;
#[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
mod tests;
mod themes;
mod view;

#[derive(Default)]
enum Page {
    #[default]
    All,
    Bookmarks,
    Boat(boat::Screen),
    Sandboxes,
    SetupSsh,
    SshProgress(std::sync::Arc<()>, String),
    Ssh,
    Themes(themes::Themes),
}

#[derive(Default)]
pub(crate) struct Switcher {
    pub query: String,
    pub selection: Range<usize>,
    selected: usize,
    hosts: Vec<String>,
    page: Page,
    scroll: ScrollHandle,
    input_scroll: ScrollHandle,
    folder_error: Option<&'static str>,
}
type Row = (Choice, String, String);

#[derive(Clone)]
enum Choice {
    Tab(usize),
    History(usize, roder_tui::NativeThread),
    Draft(usize, String, String),
    Bookmarks,
    Commands,
    Browse,
    Project(Target),
    Folder,
    FolderPath,
    Themes,
    Theme(themes::Theme),
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    Update {
        enabled: bool,
    },
    Sandboxes,
    SetupSsh,
    CloneSsh(String),
    Status,
    Connect,
    Boat(boat::Action),
    Ssh(String),
}

impl Choice {
    fn enabled(&self) -> bool {
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        if let Self::Update { enabled } = self {
            return *enabled;
        }
        !matches!(self, Self::Boat(boat::Action::Busy) | Self::Status)
    }
}

impl Workspace {
    fn dismiss_switcher(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.switcher = None;
        self.composition = None;
        w.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn open_bookmarks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.prefix = None;
        self.hide_compact_sidebar(w, cx);
        self.composition = None;
        self.reload_bookmarks();
        self.switcher = if self
            .switcher
            .as_ref()
            .is_some_and(|s| matches!(s.page, Page::Bookmarks))
        {
            None
        } else {
            Some(Switcher {
                page: Page::Bookmarks,
                ..Default::default()
            })
        };
        w.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn open_switcher(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.prefix = None;
        self.hide_compact_sidebar(w, cx);
        self.composition = None;
        if self
            .switcher
            .as_ref()
            .is_some_and(|s| !matches!(s.page, Page::Bookmarks))
        {
            self.switcher = None;
        } else {
            let mut hosts = self.hosts.clone();
            hosts.extend(self.tabs.iter().filter_map(|t| t.host.clone()));
            if let Some(home) = std::env::var_os("HOME")
                && let Ok(config) = std::fs::read_to_string(PathBuf::from(home).join(".ssh/config"))
            {
                for line in config.lines() {
                    let mut words = line.split('#').next().unwrap_or("").split_whitespace();
                    if words.next().is_some_and(|s| s.eq_ignore_ascii_case("Host")) {
                        hosts.extend(
                            words
                                .filter(|s| !s.contains(['*', '?', '!']))
                                .map(str::to_owned),
                        );
                    }
                }
            }
            hosts.sort();
            hosts.dedup();
            if self
                .projects
                .iter()
                .any(|p| p.id == self.active_project_id() && p.history_owner != self.active)
            {
                self.refresh_history();
            }
            self.switcher = Some(Switcher {
                hosts,
                ..Default::default()
            });
        }
        w.focus(&self.focus, cx);
        cx.notify();
    }
    fn choices(&self, _cx: &App) -> Vec<Row> {
        let Some(s) = &self.switcher else {
            return Vec::new();
        };
        let q = s.query.trim().to_lowercase();
        if let Page::SshProgress(_, label) = &s.page {
            return vec![(Choice::Status, label.clone(), "SSH".into())];
        }
        if matches!(s.page, Page::Sandboxes) {
            return s.provider_rows(&q);
        }
        if let Page::Boat(screen) = &s.page {
            return screen.choices(&q);
        }
        if let Page::Themes(themes) = &s.page {
            return themes.choices(&q);
        }
        let mut rows = Vec::new();
        let matches = |t: &Target| {
            t.label().to_lowercase().contains(&q) || t.detail().to_lowercase().contains(&q)
        };
        if !matches!(s.page, Page::Ssh | Page::SetupSsh) {
            if matches!(s.page, Page::All) {
                for project in self.projects.iter().filter(|p| matches(&p.target)) {
                    rows.push((
                        Choice::Project(project.target.clone()),
                        project.label(),
                        project.detail(),
                    ));
                }
            }
            for t in &self.bookmarks {
                if (matches!(s.page, Page::Bookmarks)
                    || !self.projects.iter().any(|p| p.target == *t))
                    && matches(t)
                {
                    rows.push((Choice::Project(t.clone()), t.label(), t.detail()));
                }
            }
            if matches!(s.page, Page::Bookmarks) {
                return rows;
            }
            if !self.projects.iter().any(|p| p.target == self.launch)
                && !self.bookmarks.contains(&self.launch)
                && matches(&self.launch)
            {
                rows.push((
                    Choice::Project(self.launch.clone()),
                    self.launch.label(),
                    self.launch.detail(),
                ));
            }
            for t in &self.tabs {
                let title = t.title();
                let alert = t.alert();
                if (title.to_lowercase().contains(&q) || alert.is_some_and(|a| a.matches(&q)))
                    && let Some(project) = self.projects.iter().find(|p| p.id == t.project_id)
                {
                    let detail = match alert {
                        Some(a) => format!("{} · {}", a.label(), project.label()),
                        None => project.label(),
                    };
                    rows.push((Choice::Tab(t.id), title, detail));
                }
            }
            for draft in self.drafts.iter().rev() {
                if let Some(p) = self.projects.iter().find(|p| draft.belongs_to(&p.target)) {
                    let name = draft.draft.trim().lines().next().unwrap_or("Attachments");
                    let title = format!(
                        "Reopen draft · {}",
                        name.chars().take(80).collect::<String>()
                    );
                    if title.to_lowercase().contains(&q) {
                        rows.push((
                            Choice::Draft(p.id, draft.backend.clone(), draft.thread.clone()),
                            title,
                            p.label(),
                        ));
                    }
                }
            }
            if !q.is_empty() {
                for p in &self.projects {
                    for thread in self.matching_history(p, &q) {
                        if rows.iter().any(|(choice, _, _)| matches!(choice, Choice::Draft(id, backend, thread_id) if *id == p.id && *backend == thread.backend && *thread_id == thread.id)) {
                            continue;
                        }
                        let title = thread.title.clone();
                        let source = thread
                            .attention
                            .map_or("History", |a| alerts::Alert::Request(a).label());
                        rows.push((
                            Choice::History(p.id, thread),
                            title,
                            format!("{source} · {}", p.label()),
                        ));
                    }
                }
            }
        }
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        let update = {
            let command = crate::updates::command(_cx);
            Some((
                Choice::Update {
                    enabled: command.enabled,
                },
                command.title,
                "Roder Flash".into(),
            ))
        };
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        let update = None;
        s.add_actions(&q, &mut rows, update);
        rows
    }
    fn choose(&mut self, choice: Choice, w: &mut Window, cx: &mut Context<Self>) {
        if !choice.enabled() {
            return;
        }
        self.composition = None;
        let Some(mut picker) = self.switcher.take() else {
            return;
        };
        match choice {
            Choice::Status => unreachable!("Disabled status row"),
            Choice::CloneSsh(host) => self.setup_ssh(picker, host, w, cx),
            Choice::Boat(action) => self.boat(picker, action, w, cx),
            Choice::Sandboxes | Choice::Connect | Choice::SetupSsh | Choice::Themes => {
                picker.open(match choice {
                    Choice::Sandboxes => Page::Sandboxes,
                    Choice::Connect => Page::Ssh,
                    Choice::SetupSsh => Page::SetupSsh,
                    _ => Page::Themes(self.themes()),
                });
                self.switcher = Some(picker);
                w.focus(&self.focus, cx);
                cx.notify();
            }
            Choice::Theme(theme) => {
                let Page::Themes(themes) = &picker.page else {
                    return;
                };
                let saved = roder_tui::theme::state::state_file_path()
                    .ok_or_else(|| "Could not locate the theme preferences file.".to_string())
                    .and_then(|path| themes.save(&theme.id, &path).map_err(|e| e.to_string()));
                match saved {
                    Ok(()) => {
                        for tab in &self.tabs {
                            let _ = tab.input.send(NativeInput::SetTheme(theme.id.clone()));
                        }
                    }
                    Err(error) => {
                        self.switcher = Some(picker);
                        drop(w.prompt(
                            PromptLevel::Warning,
                            "Could not change theme",
                            Some(&error),
                            &[PromptButton::ok("OK")],
                            cx,
                        ));
                    }
                }
                w.focus(&self.focus, cx);
                cx.notify();
            }
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            Choice::Update { .. } => {
                w.focus(&self.focus, cx);
                cx.notify();
                crate::updates::run_command(cx);
            }
            Choice::Tab(id) => self.open_thread_row(id, w, cx),
            Choice::Bookmarks => self.open_bookmarks(w, cx),
            Choice::Browse => {
                self.send(NativeInput::Threads);
                w.focus(&self.focus, cx);
                cx.notify();
            }
            Choice::Commands => {
                self.send(NativeInput::Commands);
                w.focus(&self.focus, cx);
                cx.notify();
            }
            Choice::Draft(project, backend, thread) => {
                if let Some(p) = self.projects.iter().find(|p| p.id == project)
                    && let Some(draft) =
                        projects::take_draft(&mut self.drafts, &p.target, &backend, &thread)
                {
                    self.add(project, Some(draft), w, cx);
                    self.hide_attached_threads(project);
                    self.persist();
                }
            }
            Choice::History(project, thread) => {
                self.activate_project(project, w, cx);
                self.open_history_thread(project, &thread, w, cx);
            }
            Choice::Project(target) => self.open_project(target, w, cx),
            Choice::Folder => self.open_folder(w, cx),
            Choice::FolderPath => {
                if let Some(target) = picker.confirm_folder(std::env::home_dir()) {
                    self.open_project(target, w, cx);
                } else {
                    self.switcher = Some(picker);
                    w.focus(&self.focus, cx);
                    cx.notify();
                }
            }
            Choice::Ssh(host) => self.open_project(Target::Ssh(host), w, cx),
        }
    }
    pub(super) fn switcher_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let rows = self.choices(cx);
        let s = self.switcher.as_mut().unwrap();
        match k.key.as_str() {
            "escape" if s.back() => self.composition = None,
            "escape" => {
                self.dismiss_switcher(w, cx);
                return true;
            }
            "tab" if rows.is_empty() => {}
            "up" | "down" | "tab" if !rows.is_empty() => {
                let step = if k.key == "up" || k.modifiers.shift {
                    -1
                } else {
                    1
                };
                s.selected = (s.selected as isize + step).rem_euclid(rows.len() as isize) as usize;
                s.scroll.scroll_to_item(s.selected);
            }
            "enter" => {
                if let Some((choice, _, _)) = rows.get(s.selected) {
                    self.choose(choice.clone(), w, cx);
                }
            }
            "a" if k.modifiers.platform => s.selection = 0..s.query.len(),
            "v" if k.modifiers.platform => {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    s.replace(None, &text);
                }
            }
            "backspace" | "delete" => {
                if s.selection.is_empty() {
                    if k.key == "backspace" {
                        s.selection.start = s.query[..s.selection.start]
                            .char_indices()
                            .next_back()
                            .map_or(0, |(i, _)| i);
                    } else {
                        s.selection.end += s.query[s.selection.end..]
                            .chars()
                            .next()
                            .map_or(0, char::len_utf8);
                    }
                }
                s.replace(None, "");
            }
            "left" | "right" => {
                let pos = if k.key == "left" {
                    s.query[..s.selection.start]
                        .char_indices()
                        .next_back()
                        .map_or(0, |(i, _)| i)
                } else {
                    s.selection.end
                        + s.query[s.selection.end..]
                            .chars()
                            .next()
                            .map_or(0, char::len_utf8)
                };
                s.selection = pos..pos;
            }
            _ => return false,
        }
        cx.notify();
        true
    }
}
impl Switcher {
    fn open(&mut self, page: Page) {
        self.replace(Some(0..self.query.len()), "");
        if let Page::Themes(themes) = &page {
            self.selected = themes.selected();
            self.scroll.scroll_to_item(self.selected);
        }
        self.page = page;
    }

    fn add_actions(&self, q: &str, rows: &mut Vec<Row>, update: Option<Row>) {
        let mut suggest_host = !q.is_empty();
        if matches!(self.page, Page::All) {
            if let Some(row) = self.folder_row() {
                rows.insert(0, row);
                return;
            }
            if "open folder".contains(q) {
                rows.push((Choice::Folder, "Open Folder".into(), "⌘O".into()));
            }
            if "bookmarks".starts_with(q) {
                rows.push((Choice::Bookmarks, "Bookmarks".into(), "›".into()));
            }
            if "commands".starts_with(q) {
                rows.push((Choice::Commands, "Commands".into(), "⌃⇧K".into()));
            }
            if "browse threads".starts_with(q) {
                rows.push((Choice::Browse, "Browse threads".into(), "›".into()));
            }
            if [
                "change theme",
                "themes",
                "appearance",
                "color theme",
                "colour theme",
            ]
            .iter()
            .any(|label| label.starts_with(q))
            {
                let index = if q.len() >= 2 { 0 } else { rows.len() };
                rows.insert(index, (Choice::Themes, "Change theme".into(), "›".into()));
                suggest_host = false;
            }
            self.add_sandboxes(q, rows);
            if let Some((choice, title, detail)) = update
                && (title.to_lowercase().starts_with(q)
                    || [
                        "updates",
                        "check for updates",
                        "update flash",
                        "update roder flash",
                    ]
                    .iter()
                    .any(|label| label.starts_with(q)))
            {
                let index = if q.len() >= 2 { 0 } else { rows.len() };
                rows.insert(index, (choice, title, detail));
                suggest_host = false;
            }
        }
        if !q.is_empty() || !matches!(self.page, Page::All) {
            self.add_destinations(q, suggest_host, rows);
        }
    }

    pub(crate) fn replace(&mut self, range: Option<Range<usize>>, text: &str) {
        let range = range.unwrap_or_else(|| self.selection.clone());
        if self.query.get(range.clone()).is_none() {
            return;
        }
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        self.query.replace_range(range.clone(), &text);
        self.folder_error = None;
        let cursor = range.start + text.len();
        self.selection = cursor..cursor;
        self.selected = 0;
        self.scroll.scroll_to_item(0);
    }
}
