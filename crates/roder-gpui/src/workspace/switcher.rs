use super::*;
use std::ops::Range;

mod active;
mod boat;
mod checkout;
mod chrome;
mod compute;
#[cfg(target_os = "macos")]
mod computer_use;
mod folders;
mod git;
mod goal;
mod input;
mod mobile;
mod remote;
#[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
mod tests;
mod themes;
mod thread;
mod view;

#[derive(Default)]
enum Page {
    #[default]
    All,
    Active(Vec<active::Entry>),
    Bookmarks,
    Boat(boat::Screen),
    Compute(compute::Screen),
    Sandboxes,
    SetupSsh,
    SshProgress(std::sync::Arc<()>, String),
    Ssh,
    Themes(themes::Themes),
    Thread(thread::Dialog),
    Goal(Box<goal::Dialog>),
    Mobile(Box<mobile::Dialog>),
    Chrome(Box<chrome::Dialog>),
    #[cfg(target_os = "macos")]
    ComputerUse(Box<computer_use::Dialog>),
    Canvas(usize, project_home::Edit),
    Git(git::Screen),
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
    Git(git::Action),
    Tab(usize),
    History(usize, roder_tui::NativeThread),
    Draft(usize, String, String),
    Restore(usize, sidebar::Bookmark),
    Bookmarks,
    Accounts,
    Mobile,
    Chrome,
    #[cfg(target_os = "macos")]
    ComputerUse,
    Setup,
    Commands,
    Split(panes::Split),
    Terminal,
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
    Compute(compute::Command),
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
    pub(super) fn open_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .tabs
            .iter()
            .any(|t| t.id == self.active && t.is_terminal())
        {
            let project = self.active_project_id();
            if let Some(tab) = self
                .tabs
                .iter()
                .find(|t| t.project_id == project && !t.is_terminal())
            {
                self.activate(tab.id, w, cx);
            } else {
                self.new_tab(w, cx);
            }
        }
        self.prefix = None;
        self.project_menu = None;
        self.hide_compact_sidebar(w, cx);
        self.dismiss_switcher(w, cx);
        self.send(NativeInput::Settings);
    }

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
            .is_some_and(|s| !matches!(s.page, Page::Bookmarks | Page::Active(_)))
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
        if matches!(
            s.page,
            Page::Thread(_) | Page::Canvas(..) | Page::Goal(_) | Page::Mobile(_) | Page::Chrome(_)
        ) {
            return Vec::new();
        }
        #[cfg(target_os = "macos")]
        if matches!(s.page, Page::ComputerUse(_)) {
            return Vec::new();
        }
        let q = s.query.trim().to_lowercase();
        if let Page::Git(screen) = &s.page {
            return screen.choices(&q);
        }
        if let Page::Active(entries) = &s.page {
            return active::results(entries, &q);
        }
        if let Page::SshProgress(_, label) = &s.page {
            return vec![(Choice::Status, label.clone(), "Git clone".into())];
        }
        if matches!(s.page, Page::Sandboxes) {
            return s.provider_rows(&q);
        }
        if let Page::Compute(screen) = &s.page {
            return screen.choices(&q);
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
                    for item in self.removed_threads(&p.target) {
                        let title = format!("Restore thread · {}", item.title);
                        if title.to_lowercase().contains(&q) {
                            rows.push((Choice::Restore(p.id, item.clone()), title, p.label()));
                        }
                    }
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
        if matches!(s.page, Page::All)
            && let Some(root) = self.local_checkout()
        {
            git::actions(&q, &mut rows, &root);
        }
        if self
            .projects
            .iter()
            .any(|p| p.id == self.active_project_id() && matches!(p.target, Target::Ssh(_)))
        {
            #[cfg(target_os = "macos")]
            rows.retain(|(choice, _, _)| !matches!(choice, Choice::ComputerUse));
            rows.retain(|(choice, _, _)| {
                !matches!(
                    choice,
                    Choice::Accounts | Choice::Setup | Choice::Mobile | Choice::Chrome
                )
            });
        }
        if matches!(s.page, Page::All)
            && q.contains("api")
            && ["api key", "computesdk api key"]
                .iter()
                .any(|label| label.starts_with(&q))
        {
            rows.insert(0, compute::key_menu());
        }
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
            Choice::Git(action) => self.git_action(action, picker, w, cx),
            Choice::Status => unreachable!("Disabled status row"),
            Choice::Mobile => self.open_mobile(picker, w, cx),
            Choice::Chrome => self.open_chrome_setup(self.active, false, w, cx),
            #[cfg(target_os = "macos")]
            Choice::ComputerUse => self.open_computer_use(self.active, w, cx),
            Choice::CloneSsh(host) => self.setup_ssh(picker, host, w, cx),
            Choice::Boat(action) => self.boat(picker, action, w, cx),
            Choice::Compute(command) => self.compute(picker, command, cx),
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
                let Page::Themes(themes) = &mut picker.page else {
                    return;
                };
                let saved = roder_tui::theme::state::state_file_path()
                    .ok_or_else(|| "Could not locate the theme preferences file.".to_string())
                    .and_then(|path| themes.save(&theme.id, &path).map_err(|e| e.to_string()));
                match saved {
                    Ok(()) => {
                        for tab in &self.tabs {
                            tab.send(NativeInput::SetTheme(theme.id.clone()));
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
            Choice::Restore(id, item) => self.restore_thread(id, &item.key, w, cx),
            Choice::Bookmarks => self.open_bookmarks(w, cx),
            Choice::Browse => {
                self.send(NativeInput::Threads);
                w.focus(&self.focus, cx);
                cx.notify();
            }
            Choice::Split(direction) => self.split_pane(direction, w, cx),
            Choice::Terminal => self.new_terminal(None, w, cx),
            Choice::Setup => self.show_setup(w, cx),
            Choice::Accounts => {
                self.send(NativeInput::Accounts);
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
        let s = self.switcher.as_mut().unwrap();
        if matches!(s.page, Page::Chrome(_)) {
            return self.chrome_key(k, w, cx);
        }
        #[cfg(target_os = "macos")]
        if matches!(s.page, Page::ComputerUse(_)) {
            return self.computer_use_key(k, w, cx);
        }
        if matches!(s.page, Page::Mobile(_)) {
            return self.mobile_key(k, w, cx);
        }
        if let Page::Git(screen) = &s.page
            && !screen.searchable()
        {
            if k.key == "escape" {
                self.dismiss_switcher(w, cx);
            }
            return true;
        }
        if matches!(s.page, Page::Goal(_)) {
            return self.goal_key(k, w, cx);
        }
        if let Page::Canvas(id, edit) = &mut s.page {
            match k.key.as_str() {
                "escape" => self.dismiss_switcher(w, cx),
                "enter" => {
                    if !s.query.trim().is_empty() {
                        let id = *id;
                        edit.set(s.query.trim().into());
                        let edit = edit.clone();
                        self.dismiss_switcher(w, cx);
                        self.save_edit(id, edit, w, cx);
                    }
                }
                _ => return s.edit_key(k, cx),
            }
            return true;
        }
        if matches!(self.switcher.as_ref().unwrap().page, Page::Thread(_)) {
            return self.thread_dialog_key(k, w, cx);
        }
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
                s.highlight((s.selected as isize + step).rem_euclid(rows.len() as isize) as usize);
                s.scroll.scroll_to_item(s.selected);
            }
            "enter" => {
                if let Some((choice, _, _)) = rows.get(s.selected) {
                    self.choose(choice.clone(), w, cx);
                }
            }
            _ => return s.edit_key(k, cx),
        }
        cx.notify();
        true
    }
}
impl Switcher {
    fn open(&mut self, page: Page) {
        self.page = Page::All;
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
                rows.push((
                    Choice::Folder,
                    "Open Folder".into(),
                    crate::input::shortcut("⌘O", "Ctrl+O").into(),
                ));
            }
            if "bookmarks".starts_with(q) {
                rows.push((Choice::Bookmarks, "Bookmarks".into(), "›".into()));
            }
            if [
                "set up chrome extension",
                "pair browser",
                "install chrome",
                "connect chrome",
            ]
            .iter()
            .any(|s| s.contains(q))
            {
                let index = if q.len() >= 2 { 0 } else { rows.len() };
                rows.insert(
                    index,
                    (
                        Choice::Chrome,
                        "Set up Chrome".into(),
                        "Install or pair the Roder extension".into(),
                    ),
                );
                suggest_host = false;
            }
            if mobile::matches(q) {
                let index = if q.len() >= 2 { 0 } else { rows.len() };
                rows.insert(
                    index,
                    (
                        Choice::Mobile,
                        "Quick Connect Mobile".into(),
                        "QR code · Wi-Fi or Tailscale".into(),
                    ),
                );
                suggest_host = false;
            }
            if "new terminal".contains(q) || q == "shell" {
                rows.push((Choice::Terminal, "New Terminal".into(), "Ctrl+`".into()));
                suggest_host = false;
            }
            for (direction, name, keys) in [
                (
                    panes::Split::Right,
                    "Split Right",
                    crate::input::shortcut("⌘D", "Ctrl+D"),
                ),
                (
                    panes::Split::Down,
                    "Split Down",
                    crate::input::shortcut("⇧⌘D", "Ctrl+Shift+D"),
                ),
            ] {
                if name.to_lowercase().contains(q) {
                    rows.push((Choice::Split(direction), name.into(), keys.into()));
                    suggest_host = false;
                }
            }
            if [
                "accounts",
                "providers",
                "codex",
                "set up codex",
                "setup codex",
                "login",
                "sign in",
                "supergrok",
                "grok build",
                "kimi",
            ]
            .iter()
            .any(|term| term.starts_with(q))
            {
                rows.push((
                    Choice::Accounts,
                    "Accounts & providers".into(),
                    "Codex and more ›".into(),
                ));
                suggest_host = false;
            }
            if [
                "set up roder flash",
                "setup",
                "onboarding",
                "permissions",
                "claude code",
                "codex",
            ]
            .iter()
            .any(|term| term.contains(q))
            {
                rows.push((
                    Choice::Setup,
                    "Set up Roder Flash".into(),
                    "New session".into(),
                ));
                suggest_host = false;
            }
            #[cfg(target_os = "macos")]
            if computer_use::matches(q) {
                // Typing the feature's name should select it, not an SSH host.
                let index = if q.len() >= 4 { 0 } else { rows.len() };
                rows.insert(
                    index,
                    (
                        Choice::ComputerUse,
                        "Set up computer use".into(),
                        "Mac permissions".into(),
                    ),
                );
                suggest_host = false;
            }
            if "commands".starts_with(q) {
                rows.push((
                    Choice::Commands,
                    "Commands".into(),
                    crate::input::shortcut("⌃⇧K", "Ctrl+Shift+K").into(),
                ));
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
}
