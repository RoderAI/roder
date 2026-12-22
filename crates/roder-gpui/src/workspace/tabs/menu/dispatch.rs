use super::{Bookmark, Command, Selection, Target, Workspace};
use gpui::{prelude::*, *};
use roder_tui::{NativeAutomationChange, NativeThreadAction};

impl Command {
    pub(super) fn shortcut(key: &str, m: Modifiers, thread: bool) -> Option<Self> {
        let primary = m.platform || (!cfg!(target_os = "macos") && m.control);
        match key {
            "b" if primary
                && !(m.platform && m.control)
                && (m.shift, m.alt) == (!thread, thread) =>
            {
                Some(Self::Bookmark)
            }
            "w" if primary && m.shift && !thread => Some(Self::Close),
            "[" if primary && m.alt && !thread => Some(Self::Left),
            "]" if primary && m.alt && !thread => Some(Self::Right),
            _ if !thread || m.platform || m.control || m.alt => None,
            "r" => Some(Self::Rename),
            "p" => Some(Self::Bookmark),
            "a" => Some(Self::Archive),
            _ => None,
        }
    }
}

impl Workspace {
    pub(super) fn run_action(&mut self, choice: Selection, w: &mut Window, cx: &mut Context<Self>) {
        let Some(mut open) = self.project_menu.take() else {
            return;
        };
        let id = open.id;
        cx.notify();
        let Some(project) = self.projects.iter().find(|p| p.id == id) else {
            return;
        };
        let command = match choice {
            Selection::Color(color) => {
                let key = open.thread.as_ref().map(|b| &b.key);
                let current = self.color_for(id, key);
                let next = color.filter(|&label| Some(label) != current);
                if let Err(err) = self.set_color(id, key, next) {
                    drop(w.prompt(
                        PromptLevel::Warning,
                        "Could not save color label",
                        Some(&err.to_string()),
                        &[PromptButton::ok("OK")],
                        cx,
                    ));
                }
                return;
            }
            Selection::Action(command) => command,
        };
        if !open
            .actions(project, self.projects.len())
            .contains(&command)
        {
            return;
        }
        if let Command::Tag(label) = command
            && let Some(thread) = &open.thread
        {
            if let Err(err) = self.labels.toggle_work(
                self.dir.parent().unwrap(),
                &project.target,
                &thread.key,
                label,
            ) {
                Self::action_error(&format!("Could not save work labels: {err}"), w, cx);
            } else if label.is_some() {
                self.project_menu = Some(open);
            }
            return;
        }
        if command.submenu() || command == Command::Back {
            if command == Command::Move {
                open.destinations.clear();
                for t in self
                    .projects
                    .iter()
                    .map(|p| &p.target)
                    .chain(&self.bookmarks)
                {
                    if matches!(t, Target::Local(_))
                        && *t != project.target
                        && !open.destinations.contains(t)
                    {
                        open.destinations.push(t.clone());
                    }
                }
            }
            open.change_page(command);
            self.project_menu = Some(open);
            return;
        }
        let paused = open.automations_paused(project);
        let Some(thread) = open.thread else {
            match command {
                Command::Bookmark => self.toggle_bookmark(id, cx),
                Command::Close => self.close_project(id, w, cx),
                Command::Left => self.move_project_by(id, -1, cx),
                Command::Right => self.move_project_by(id, 1, cx),
                _ => {}
            }
            return;
        };
        let target = project.target.clone();
        match command {
            Command::PauseAutomation | Command::DeleteAutomation => {
                let change = match command {
                    Command::DeleteAutomation => NativeAutomationChange::Delete,
                    _ if paused => NativeAutomationChange::Resume,
                    _ => NativeAutomationChange::Pause,
                };
                let action = NativeThreadAction::Automations(change);
                self.thread_operation(id, thread, action, w, cx);
            }
            Command::Bookmark => self.toggle_thread_bookmark(id, thread, cx),
            Command::SplitPane(direction) if id == self.active_project_id() => {
                self.split_thread(Some(&thread.thread()), direction, w, cx);
            }
            Command::Rename | Command::Delete => {
                self.thread_dialog(id, thread, command == Command::Delete, w, cx)
            }
            Command::Fork => self.thread_operation(id, thread, NativeThreadAction::Fork, w, cx),
            Command::Archive => {
                self.thread_operation(id, thread, NativeThreadAction::Archive, w, cx)
            }
            Command::Remove => self.remove_from_list(id, thread, w, cx),
            Command::CopyTitle | Command::CopyId | Command::CopyResume => {
                let (backend, thread_id) = thread.key.pair();
                let text = match command {
                    Command::CopyTitle => thread.title.clone(),
                    Command::CopyId => thread_id.to_string(),
                    _ => resume_command(&target, backend, thread_id),
                };
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            Command::Flash => self.open_history_thread(id, &thread.thread(), w, cx),
            Command::FileManager | Command::Terminal => {
                if let Target::Local(path) = target {
                    self.open_project_in(command, path, w, cx);
                }
            }
            Command::Destination(i) => {
                if let Some(Target::Local(path)) = open.destinations.get(i) {
                    self.move_to_folder(id, thread, path.clone(), w, cx);
                }
            }
            Command::ChooseFolder => self.choose_thread_destination(id, thread, w, cx),
            _ => {}
        }
    }

    fn choose_thread_destination(
        &self,
        id: usize,
        thread: Bookmark,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = self.pick_paths(crate::path_picker::Purpose::Projects, cx);
        cx.spawn_in(w, async move |this, cx| {
            if let Some(paths) = paths.await {
                let _ = this.update_in(cx, |app, w, cx| {
                    if paths.len() != 1 {
                        Self::action_error("Choose one destination folder.", w, cx);
                    } else {
                        app.move_to_folder(id, thread, paths[0].clone(), w, cx);
                    }
                });
            }
        })
        .detach();
    }

    fn open_project_in(
        &self,
        command: Command,
        path: std::path::PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app = command.external_app();
        let task = cx.background_executor().spawn(async move {
            let mut launcher = project_launcher(command, &path);
            // Explorer may return a nonzero status after forwarding to an existing
            // window. A terminal can stay open for the entire desktop session.
            #[cfg(windows)]
            return launcher.spawn().is_ok();
            #[cfg(not(windows))]
            launcher.status().is_ok_and(|status| status.success())
        });
        cx.spawn_in(w, async move |this, cx| {
            if !task.await {
                let _ = this.update_in(cx, |_, w, cx| {
                    Self::action_error(&format!("Could not open this folder in {app}."), w, cx)
                });
            }
        })
        .detach();
    }
}

fn project_launcher(command: Command, path: &std::path::Path) -> std::process::Command {
    use std::process::Command as Process;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let path = dunce::simplified(path);
        let root = std::path::PathBuf::from(
            std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()),
        );
        if command == Command::FileManager {
            let mut explorer = Process::new(root.join("explorer.exe"));
            explorer.arg(path);
            return explorer;
        }
        let mut shell = Process::new(root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
        shell
            .current_dir(path)
            .arg("-NoProfile")
            .creation_flags(0x10); // CREATE_NEW_CONSOLE
        shell
    }
    #[cfg(target_os = "macos")]
    {
        let mut open = Process::new("/usr/bin/open");
        open.arg("-a").arg(command.external_app()).arg(path);
        open
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        if command == Command::FileManager {
            let mut open = Process::new("xdg-open");
            open.arg(path);
            return open;
        }
        let mut terminal = Process::new("x-terminal-emulator");
        terminal.current_dir(path);
        terminal
    }
}

fn resume_command(target: &Target, backend: &str, id: &str) -> String {
    #[cfg(windows)]
    if let Target::Local(path) = target {
        return powershell_resume(&dunce::simplified(path).to_string_lossy(), backend, id);
    }
    fn quote(s: &str) -> String {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
    let command = format!("roder --backend {} resume {}", quote(backend), quote(id));
    match target {
        Target::Local(path) => format!("cd -- {} && {command}", quote(&path.to_string_lossy())),
        Target::Ssh(_) => command,
    }
}

#[cfg(any(test, windows))]
fn powershell_resume(path: &str, backend: &str, id: &str) -> String {
    fn quote(value: &str) -> String {
        let mut literal = String::from("'");
        for ch in value.chars() {
            if matches!(ch, '\'' | '‘' | '’' | '‚' | '‛') {
                literal.push('\'');
            }
            literal.push(ch);
        }
        literal.push('\'');
        literal
    }
    format!(
        "Set-Location -LiteralPath {} -ErrorAction Stop; roder --backend {} resume {}",
        quote(path),
        quote(backend),
        quote(id)
    )
}

#[cfg(test)]
mod tests {
    use super::{Command, Target, resume_command};
    #[test]
    fn menu_bookmarks_use_the_shortcut_for_the_target() {
        for thread in [false, true] {
            let modifiers = gpui::Modifiers {
                platform: true,
                shift: !thread,
                alt: thread,
                ..Default::default()
            };
            assert_eq!(
                Command::shortcut("b", modifiers, thread),
                Some(Command::Bookmark)
            );
            assert_eq!(Command::shortcut("b", modifiers, !thread), None);
            assert_eq!(Command::shortcut("d", modifiers, thread), None);
        }
    }

    #[test]
    fn powershell_resume_preserves_literal_arguments() {
        assert_eq!(
            super::powershell_resume(r"C:\dev's folder\[test]", "roder", "one '$two"),
            r"Set-Location -LiteralPath 'C:\dev''s folder\[test]' -ErrorAction Stop; roder --backend 'roder' resume 'one ''$two'"
        );
        assert_eq!(
            resume_command(&Target::Ssh("host".into()), "roder", "one two"),
            "roder --backend 'roder' resume 'one two'"
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn resume_quotes_ids_and_directories_as_literal_arguments() {
        let path = Target::Local("/Users/user/dev's folder".into());
        assert_eq!(
            resume_command(&path, "roder", "one two"),
            "cd -- '/Users/user/dev'\\''s folder' && roder --backend 'roder' resume 'one two'"
        );
    }
    #[test]
    fn letter_shortcuts_are_limited_to_threads() {
        for (key, action) in [
            ("r", Command::Rename),
            ("a", Command::Archive),
            ("p", Command::Bookmark),
        ] {
            assert_eq!(
                Command::shortcut(key, Default::default(), true),
                Some(action)
            );
            assert_eq!(Command::shortcut(key, Default::default(), false), None);
        }
    }
}
