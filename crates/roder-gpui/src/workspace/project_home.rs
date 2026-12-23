use super::*;
use crate::{icons::Icon, theme::ChromeColors, typography};
use roder_tui::{
    NativeThread, NativeThreadAction, NativeThreadOutcome,
    project_canvas::{self, Block, Board, Content, Issue, Status, Store},
};
mod panel;

#[derive(Default)]
pub(super) struct Home {
    // The sidebar's history owner can be a different tab or backend.
    workers: Arc<[NativeThread]>,
    settings: bool,
    status_menu: Option<i64>,
    pub manager: Option<String>,
    board: Option<Result<Arc<Board>, String>>,
    opening: bool,
    generation: usize,
}

impl Home {
    pub fn owns(&self, tab: &Tab) -> bool {
        self.manager.as_ref().is_some_and(|id| {
            tab.frame.as_ref().map_or_else(
                || {
                    tab.saved
                        .as_ref()
                        .is_some_and(|s| s.backend == "roder" && &s.thread == id)
                },
                |f| f.backend == "roder" && &f.session_thread_id == id,
            )
        })
    }
}

#[derive(Clone)]
pub(super) enum Edit {
    Issue(Issue),
    Block(u64, Block),
}

impl Edit {
    pub fn text(&self) -> &str {
        match self {
            Self::Issue(i) => &i.title,
            Self::Block(_, b) => match &b.content {
                Content::Note { text } => text,
                Content::Decision { reason } => reason,
                Content::Metric { value, .. } => value,
                _ => &b.title,
            },
        }
    }

    pub fn set(&mut self, input: String) {
        match self {
            Self::Issue(i) => i.title = input,
            Self::Block(_, b) => match &mut b.content {
                Content::Note { text } => *text = input,
                Content::Decision { reason } => *reason = input,
                Content::Metric { value, .. } => *value = input,
                _ => b.title = input,
            },
        }
    }

    fn save(self, root: &std::path::Path) -> anyhow::Result<()> {
        match self {
            Self::Issue(i) => {
                Store::open(root)?.issue(&i)?;
            }
            Self::Block(revision, b) => {
                let mut canvas = project_canvas::read(root)?;
                anyhow::ensure!(
                    revision == canvas.revision,
                    "Canvas changed. Review the new version before editing."
                );
                canvas.put(b);
                project_canvas::save(root, canvas)?;
            }
        }
        Ok(())
    }
}

impl Workspace {
    pub(super) fn sync_home(
        &mut self,
        tab_id: usize,
        threads: &Arc<[NativeThread]>,
        cx: &mut Context<Self>,
    ) {
        let Some(manager) = threads
            .iter()
            .find(|t| t.coordinator && t.backend == "roder")
        else {
            return;
        };
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let Some(p) = self
            .projects
            .iter_mut()
            .find(|p| p.id == tab.project_id && matches!(p.target, Target::Local(_)))
        else {
            return;
        };
        p.home.manager = Some(manager.id.clone());
        if p.home.owns(tab) || p.home.workers.is_empty() {
            p.home.workers = threads.clone();
        }
        if p.home.owns(tab)
            || (p.home.board.is_none()
                && self
                    .tabs
                    .iter()
                    .any(|t| t.project_id == p.id && p.home.owns(t)))
        {
            let id = p.id;
            self.load_board(id, cx);
        }
    }

    fn load_board(&mut self, id: usize, cx: &mut Context<Self>) {
        let p = self.project_mut(id);
        let Target::Local(root) = p.target.clone() else {
            return;
        };
        p.home.generation += 1;
        let generation = p.home.generation;
        let job = self
            .runtime
            .spawn_blocking(move || Store::board(&root).map(Arc::new).map_err(|e| e.to_string()));
        cx.spawn(async move |this, cx| {
            let result = job.await.unwrap_or_else(|e| Err(e.to_string()));
            let _ = this.update(cx, |app, cx| {
                if let Some(p) = app
                    .projects
                    .iter_mut()
                    .find(|p| p.id == id && p.home.generation == generation)
                {
                    p.home.board = Some(result);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn save_edit(
        &mut self,
        id: usize,
        edit: Edit,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.update_board(id, move |root| edit.save(root), w, cx);
    }

    fn update_board(
        &mut self,
        id: usize,
        update: impl FnOnce(&std::path::Path) -> anyhow::Result<()> + Send + 'static,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Target::Local(root)) = self
            .projects
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.target.clone())
        else {
            return;
        };
        let job = self.runtime.spawn_blocking(move || update(&root));
        cx.spawn_in(w, async move |this, cx| {
            let result = job.await;
            let _ = this.update_in(cx, |app, w, cx| {
                if let Err(e) = result.map_err(anyhow::Error::from).and_then(|r| r) {
                    Self::action_error(&e.to_string(), w, cx);
                }
                if let Some(p) = app.projects.iter().find(|p| p.id == id) {
                    if let Some(t) = app
                        .tabs
                        .iter()
                        .find(|t| t.project_id == id && p.home.owns(t))
                        && let super::Content::Chat { refresh, .. } = &t.content
                    {
                        refresh.project_changed();
                    }
                    app.load_board(id, cx);
                }
            });
        })
        .detach();
    }

    fn open_home(&mut self, id: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.projects.iter().find(|p| p.id == id && !p.home.opening) else {
            return;
        };
        if let Some(t) = self
            .tabs
            .iter()
            .find(|t| t.project_id == id && p.home.owns(t))
        {
            self.activate(t.id, w, cx);
            self.hide_compact_sidebar(w, cx);
            self.refresh_history();
            return;
        }
        let Some(tab) = self
            .tabs
            .iter()
            .find(|t| t.project_id == id && t.frame.as_ref().is_some_and(|f| f.backend == "roder"))
        else {
            return Self::action_error(
                "Select the Roder backend to open the project manager.",
                w,
                cx,
            );
        };
        let super::Content::Chat { refresh, .. } = &tab.content else {
            return;
        };
        let worker = refresh.clone();
        self.project_mut(id).home.opening = true;
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let result = worker
                .perform("roder", "", NativeThreadAction::OpenProject)
                .await;
            let _ = this.update_in(cx, |app, w, cx| {
                let Some(p) = app.projects.iter_mut().find(|p| p.id == id) else {
                    return;
                };
                p.home.opening = false;
                match result {
                    Ok(NativeThreadOutcome::ProjectOpened(t)) => {
                        p.home.manager = Some(t.id.clone());
                        app.open_history_thread(id, &t, w, cx);
                        app.load_board(id, cx);
                    }
                    Err(e) => Self::action_error(&e, w, cx),
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn project_entry(
        &self,
        p: &Project,
        c: ChromeColors,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = p.id;
        let active = self
            .tabs
            .iter()
            .any(|t| t.id == self.active && p.home.owns(t));
        let count = p
            .home
            .board
            .as_ref()
            .and_then(|b| b.as_ref().ok())
            .map(|b| b.issues.iter().filter(|i| i.status != Status::Done).count())
            .unwrap_or_default();
        div()
            .id("project-home")
            .role(Role::Button)
            .aria_label("Open project canvas")
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(30.))
            .px_2()
            .rounded_md()
            .cursor_pointer()
            .text_size(px(typography::UI))
            .text_color(c.ink)
            .when(active, |d| d.bg(c.selected).text_color(c.selected_ink))
            .hover(|d| d.bg(c.selected))
            .child(Icon::Bookmarked.draw(c.muted))
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::MEDIUM)
                    .child(if p.home.opening {
                        "Opening project…"
                    } else {
                        ".roder/project"
                    }),
            )
            .when(count > 0, |d| {
                d.child(div().text_color(c.muted).child(count.to_string()))
            })
            .on_click(cx.listener(move |app, _, w, cx| app.open_home(id, w, cx)))
    }
}
