use super::{Open, Selection};
use crate::workspace::labels::WorkLabel;
use crate::workspace::panes::Split;
use crate::{icons::Icon, session::Target, workspace::Project};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Bookmark,
    Left,
    Right,
    Close,
    Rename,
    Work,
    Tag(Option<WorkLabel>),
    Fork,
    SplitPane(Split),
    PauseAutomation,
    DeleteAutomation,
    Copy,
    Archive,
    Delete,
    Move,
    Remove,
    OpenIn,
    Back,
    CopyTitle,
    CopyId,
    CopyResume,
    Destination(usize),
    ChooseFolder,
    Flash,
    FileManager,
    Terminal,
}

use Command::*;

impl Command {
    pub(super) fn external_app(self) -> &'static str {
        match self {
            FileManager if cfg!(windows) => "File Explorer",
            FileManager if cfg!(target_os = "macos") => "Finder",
            FileManager => "File manager",
            Terminal if cfg!(windows) => "PowerShell",
            Terminal => "Terminal",
            _ => unreachable!(),
        }
    }

    pub(super) fn available(count: usize, thread: bool) -> &'static [Self] {
        if thread {
            &[
                Rename,
                Bookmark,
                Work,
                PauseAutomation,
                DeleteAutomation,
                SplitPane(Split::Right),
                SplitPane(Split::Down),
                Fork,
                Copy,
                Archive,
                Delete,
                Move,
                Remove,
                OpenIn,
            ]
        } else if count > 1 {
            &[Bookmark, Left, Right, Close]
        } else {
            &[Bookmark, Close]
        }
    }

    pub(super) fn submenu(self) -> bool {
        matches!(self, Work | Copy | Move | OpenIn)
    }

    pub(super) fn divider(self) -> bool {
        matches!(
            self,
            Left | Close | Move | OpenIn | CopyTitle | Flash | Destination(0)
        )
    }

    pub(super) fn details(
        self,
        open: &Open,
        project: &Project,
        pinned: bool,
    ) -> (String, Option<Icon>, &'static str) {
        let (name, icon, shortcut) = match self {
            Bookmark if open.is_thread() => {
                (if pinned { "Unpin" } else { "Pin" }, Some(Icon::Pin), "P")
            }
            Bookmark => (
                if pinned {
                    "Remove Bookmark"
                } else {
                    "Bookmark"
                },
                None,
                crate::input::shortcut("⇧⌘B", "Ctrl+Shift+B"),
            ),
            Left => (
                "Move Tab Left",
                None,
                crate::input::shortcut("⌥⌘[", "Ctrl+Alt+["),
            ),
            Right => (
                "Move Tab Right",
                None,
                crate::input::shortcut("⌥⌘]", "Ctrl+Alt+]"),
            ),
            Close => (
                "Close Tab",
                None,
                crate::input::shortcut("⇧⌘W", "Ctrl+Shift+W"),
            ),
            Rename => ("Rename", Some(Icon::Pencil), "R"),
            Work => ("Work labels", Some(Icon::Branch), ""),
            Tag(Some(label)) => (label.name(), Some(label.icon()), ""),
            Tag(None) => ("Clear work labels", None, ""),
            Fork => ("Fork", Some(Icon::Fork), ""),
            SplitPane(Split::Right) => ("Split Right", Some(Icon::SplitRight), ""),
            SplitPane(Split::Down) => ("Split Down", Some(Icon::SplitDown), ""),
            PauseAutomation => (
                if open.automations_paused(project) {
                    "Resume automation"
                } else {
                    "Pause automation"
                },
                Some(Icon::Clock),
                "",
            ),
            DeleteAutomation => ("Remove automation", Some(Icon::Close), ""),
            Copy => ("Copy", Some(Icon::Copy), ""),
            Archive => ("Archive", Some(Icon::Archive), "A"),
            Delete => ("Delete", Some(Icon::Trash), ""),
            Move => ("Move to project", Some(Icon::MoveFolder), ""),
            Remove => {
                return (
                    format!("Remove from {}", project.label()),
                    Some(Icon::RemoveFolder),
                    "",
                );
            }
            OpenIn => ("Open in", Some(Icon::Open), ""),
            Back => ("Back", Some(Icon::Back), ""),
            CopyTitle => ("Copy title", Some(Icon::Pencil), ""),
            CopyId => ("Copy thread ID", Some(Icon::Copy), ""),
            CopyResume => ("Copy resume command", Some(Icon::Terminal), ""),
            Destination(i) => {
                let target = &open.destinations[i];
                let label = target.label();
                let duplicate = open
                    .destinations
                    .iter()
                    .any(|t| t != target && t.label() == label);
                return (
                    if duplicate { target.detail() } else { label },
                    Some(Icon::Folder),
                    "",
                );
            }
            ChooseFolder => ("Choose folder…", Some(Icon::Folder), ""),
            Flash => ("Roder Flash", Some(Icon::Conversation), ""),
            FileManager => (self.external_app(), Some(Icon::Folder), ""),
            Terminal => (self.external_app(), Some(Icon::Terminal), ""),
        };
        (name.into(), icon, shortcut)
    }
}

impl Open {
    fn automations<'a>(&self, project: &'a Project) -> &'a [roder_tui::NativeAutomation] {
        let key = self.thread.as_ref().map(|thread| thread.key.pair());
        project
            .history
            .iter()
            .find(|t| Some((t.backend.as_str(), t.id.as_str())) == key)
            .map_or(&[], |t| &t.automations)
    }

    pub(super) fn automations_paused(&self, project: &Project) -> bool {
        self.automations(project).iter().all(|a| a.paused)
    }

    pub(super) fn actions(&self, project: &Project, count: usize) -> Vec<Command> {
        let Some(thread) = &self.thread else {
            return Command::available(count, false).to_vec();
        };
        let (backend, _) = thread.key.pair();
        let local = matches!(project.target, Target::Local(_));
        match self.page {
            Some(Work) => std::iter::once(Back)
                .chain(WorkLabel::ALL.map(|label| Tag(Some(label))))
                .chain([Tag(None)])
                .collect(),
            Some(Copy) => vec![Back, CopyTitle, CopyId, CopyResume],
            Some(Move) => std::iter::once(Back)
                .chain((0..self.destinations.len()).map(Destination))
                .chain([ChooseFolder])
                .collect(),
            Some(OpenIn) if local => vec![Back, Flash, FileManager, Terminal],
            Some(OpenIn) => vec![Back, Flash],
            _ => Command::available(count, true)
                .iter()
                .copied()
                .filter(|item| match item {
                    Delete => backend == "roder",
                    PauseAutomation | DeleteAutomation => !self.automations(project).is_empty(),
                    // Pi and Antigravity only stop the session on archive.
                    Archive => matches!(backend, "roder" | "codex" | "claude-code"),
                    Rename | Fork => matches!(backend, "roder" | "pi"),
                    Move => local && backend == "roder",
                    _ => true,
                })
                .collect(),
        }
    }

    pub(super) fn change_page(&mut self, command: Command) {
        if command == Back {
            self.selected = Selection::Action(self.page.take().unwrap_or(Bookmark));
        } else {
            self.page = Some(command);
            self.selected = Selection::Action(Back);
        }
        self.scroll = Default::default();
    }
}
