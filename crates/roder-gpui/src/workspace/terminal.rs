//! Terminals are ephemeral workspace tabs, not chat controllers.
mod engine;
mod find;
mod input;
mod paint;

use super::*;
use engine::{Program, Session};

#[derive(Default)]
pub(super) struct Title {
    shell: String,
    exited: bool,
    pub(super) custom: Option<String>,
}

impl Title {
    pub(super) fn name(&self, id: usize) -> String {
        if let Some(custom) = &self.custom {
            custom.clone()
        } else if self.shell.is_empty() || self.exited {
            format!("Terminal {id}")
        } else {
            format!("Terminal {id} · {}", self.shell)
        }
    }

    pub(super) fn label(&self, id: usize) -> String {
        let mut name = self.name(id);
        if self.exited {
            name.push_str(" · Exited");
        }
        name
    }
}

pub(super) struct Terminal {
    session: Session,
    pub(super) focus: FocusHandle,
    title: String,
    exited: bool,
    marked: String,
    find: Option<String>,
    scroll: f32,
    dragging: bool,
    font_size: f32,
    bounds: Bounds<Pixels>,
}

struct TitleChanged;
impl EventEmitter<TitleChanged> for Terminal {}

impl Terminal {
    fn create(
        session: Session,
        mut events: tokio::sync::mpsc::Receiver<()>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        cx.on_focus(&focus, w, |term, _, cx| {
            term.session.focus(true);
            cx.notify();
        })
        .detach();
        cx.on_blur(&focus, w, |term, _, cx| {
            term.session.focus(false);
            cx.notify();
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while events.recv().await.is_some() {
                if this
                    .update(cx, |term, cx| {
                        let (title, exited) = term.session.status();
                        if term.title != title || term.exited != exited {
                            term.title = title;
                            term.exited = exited;
                            cx.emit(TitleChanged);
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
                // Coalesce bursts without polling idle shells.
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(8))
                    .await;
            }
        })
        .detach();
        Self {
            session,
            focus,
            title: String::new(),
            exited: false,
            marked: String::new(),
            find: None,
            scroll: 0.,
            dragging: false,
            font_size: 14.,
            bounds: Default::default(),
        }
    }
}

impl Workspace {
    /// Open a shell in a new pane, keeping the focused one on screen. Without a
    /// direction it goes below a chat, or beside another terminal so repeated
    /// shells do not become thin strips.
    pub(super) fn new_terminal(
        &mut self,
        split: Option<panes::Split>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let split = split.unwrap_or_else(|| {
            let active = self.tabs.iter().find(|t| t.id == self.active);
            if active.is_some_and(Tab::is_terminal) {
                panes::Split::Right
            } else {
                panes::Split::Down
            }
        });
        self.open_terminal(Program::Shell, Some(split), w, cx);
    }

    pub(crate) fn claude_login(&mut self, tab: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.active == tab {
            self.open_terminal(Program::ClaudeLogin, None, w, cx);
        }
    }

    fn open_terminal(
        &mut self,
        program: Program,
        split: Option<panes::Split>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let project = self.active_project_id();
        if project == 0 {
            return;
        }
        let target = &self.project_mut(project).target;
        let (session, events) = match Session::open(target, program) {
            Ok(pair) => pair,
            Err(err) => {
                drop(w.prompt(
                    PromptLevel::Warning,
                    "Could not open terminal",
                    Some(&err.to_string()),
                    &[PromptButton::ok("OK")],
                    cx,
                ));
                return;
            }
        };
        let host = match target {
            Target::Local(_) => None,
            Target::Ssh(host) => Some(host.clone()),
        };
        let view = cx.new(|cx| Terminal::create(session, events, w, cx));
        let id = self.next_id;
        self.next_id += 1;
        cx.subscribe(&view, move |app, view, _: &TitleChanged, cx| {
            if let Some(tab) = app.tabs.iter_mut().find(|t| t.id == id)
                && let Content::Terminal { title, .. } = &mut tab.content
            {
                let term = view.read(cx);
                title.shell.clone_from(&term.title);
                title.exited = term.exited;
                cx.notify();
            }
        })
        .detach();
        if let Some(direction) = split {
            let active = self.active;
            let p = self.project_mut(project);
            p.zoomed = false;
            p.panes.split(active, id, direction);
        }
        self.tabs.push(Tab::new(
            id,
            project,
            host,
            None,
            Content::Terminal {
                view,
                title: Title {
                    custom: (program == Program::ClaudeLogin).then(|| "Claude sign-in".into()),
                    ..Default::default()
                },
            },
        ));
        self.open_thread_row(id, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::Title;

    #[test]
    fn manual_terminal_name_survives_shell_titles_and_exit() {
        let mut title = Title::default();
        assert_eq!(title.label(3), "Terminal 3");
        title.shell = "zsh".into();
        assert_eq!(title.label(3), "Terminal 3 · zsh");
        title.custom = Some("Build".into());
        title.shell = "cargo".into();
        assert_eq!(title.label(3), "Build");
        title.exited = true;
        assert_eq!(title.label(3), "Build · Exited");
        assert_eq!(title.name(3), "Build");
    }
}
