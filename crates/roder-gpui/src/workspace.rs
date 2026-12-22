mod activity;
mod alerts;
mod disclosures;
mod effort;
mod files;
mod fps;
mod git_status;
mod keyboard;
mod labels;
mod onboarding;
mod panes;
mod plan;
mod project_home;
mod projects;
mod render;
mod sidebar;
mod surfaces;
mod switcher;
mod tabs;
mod terminal;
mod thread_actions;
mod transcript;
mod welcome;
use crate::session::{self, SavedSession, SavedTab, Target};
use crate::{input, theme::GROUND};
use crossterm::event::{Event, KeyEventKind};
use gpui::{prelude::*, *};
pub(crate) use panes::layout::Layout as PaneLayout;
use projects::Project;
use roder_tui::{NativeInput, NativeSurface, NativeViewState};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::runtime::Handle;
use tokio::sync::mpsc;
pub(crate) use transcript::{Extent, History, Jump, RowContext};

enum Content {
    Chat {
        input: mpsc::UnboundedSender<NativeInput>,
        refresh: roder_tui::NativeThreadRefresh,
    },
    Terminal {
        view: Entity<terminal::Terminal>,
        title: terminal::Title,
    },
}

struct Tab {
    effort: effort::EffortState,
    id: usize,
    project_id: usize,
    content: Content,
    host: Option<String>,
    frame: Option<Arc<NativeViewState>>,
    error: Option<String>,
    history: History,
    chat_scroll: ListState,
    palette_scroll: UniformListScrollHandle,
    disclosures: std::collections::HashSet<String>,
    surfaces: surfaces::Cache,
    saved: Option<SavedTab>,
    restoring_draft: bool,
}

pub struct Workspace {
    titlebar: crate::titlebar::Material,
    ultra_track: Entity<effort::UltraTrack>,
    model_anchor: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    tabs: Vec<Tab>,
    active: usize,
    resizing: Option<panes::Resize>,
    moving_pane: Option<Point<Pixels>>,
    /// Where a dragged sidebar row would open, while it is over the panes.
    drop_split: Option<(usize, panes::Side)>,
    hosts: Vec<String>,
    next_id: usize,
    tab_scroll: ScrollHandle,
    project_menu: Option<tabs::menu::Open>,
    plan_open: bool,
    pub(crate) details_tab: Option<usize>,
    pub(crate) switcher: Option<switcher::Switcher>,
    prefix: Option<std::time::Instant>,
    args: Vec<String>,
    setup: Option<onboarding::Setup>,
    dir: PathBuf,
    launch: Target,
    projects: Vec<Project>,
    bookmarks: Vec<Target>,
    labels: labels::Labels,
    git: git_status::Monitor,
    closed: Vec<SavedTab>,
    drafts: Vec<SavedTab>,
    open_sidebars: Vec<Target>,
    sidebar_compact: bool,
    sidebar_cursor: Option<usize>,
    sidebar_hover: Option<(usize, usize)>,
    sidebar_focus: FocusHandle,
    sidebar_visible: bool,
    sidebar_slide: Option<(std::time::Instant, f32)>,
    sidebar_peek: sidebar::Peek,
    thread_layouts: sidebar::Layouts,
    pending_threads: std::collections::HashSet<(usize, sidebar::ThreadKey)>,
    runtime: Handle,
    recording: Option<roder::DesktopRecording>,
    focus: FocusHandle,
    pub(crate) composition: Option<crate::text_input::Composition>,
    pub(crate) layout: std::cell::RefCell<Option<TextLayout>>,
    pub(crate) selection: crate::selection::Selection,
}

fn system_dark(window: &Window) -> bool {
    matches!(
        window.appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

impl Workspace {
    pub fn new(
        args: Vec<String>,
        runtime: Handle,
        dir: PathBuf,
        saved: SavedSession,
        recording: Option<roder::DesktopRecording>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        #[cfg(any(target_os = "linux", windows))]
        Self::disconnect_tabs_on_close(window, cx);
        cx.observe_window_appearance(window, |app, window, _| {
            let dark = system_dark(window);
            for tab in &app.tabs {
                tab.send(NativeInput::SystemAppearance { dark });
            }
        })
        .detach();
        #[cfg(target_os = "macos")]
        crate::motion::refresh(cx);
        #[cfg(target_os = "macos")]
        cx.observe_window_activation(window, |app, window, cx| {
            if window.is_window_active() {
                crate::motion::refresh(cx);
                app.titlebar.refresh(window, cx);
                if app.setup.is_some() {
                    app.refresh_setup(cx);
                }
                app.refresh_computer_use(cx);
                app.reload_bookmarks();
                app.labels.reload(app.dir.parent().unwrap());
                app.refresh_visible_history();
                cx.notify();
                // Automatic Updates is shared across project processes.
                #[cfg(target_arch = "aarch64")]
                crate::app_menu::refresh(cx);
            } else {
                app.prefix = None;
                app.close_plan(cx);
                app.dismiss_peek(cx);
                if app.project_menu.take().is_some() {
                    cx.notify();
                }
            }
        })
        .detach();
        let focus = cx.focus_handle();
        cx.observe_window_visibility(window, |_, visibility, _, cx| {
            if visibility.is_visible() {
                cx.notify();
            }
        })
        .detach();
        window.focus(&focus, cx);
        let mut app = Self {
            titlebar: crate::titlebar::Material::new(window, cx),
            model_anchor: Default::default(),
            ultra_track: cx.new(|_| effort::UltraTrack),
            launch: Target::local(std::env::current_dir().expect("workspace directory")),
            projects: Vec::new(),
            bookmarks: session::bookmarks(dir.parent().expect("workspace state directory"))
                .unwrap_or_default(),
            closed: saved.closed,
            drafts: saved.drafts,
            open_sidebars: saved.open_sidebars,
            sidebar_compact: sidebar::compact(window),
            sidebar_cursor: None,
            sidebar_hover: None,
            sidebar_focus: cx.focus_handle().tab_stop(true),
            sidebar_visible: false,
            sidebar_slide: None,
            sidebar_peek: Default::default(),
            thread_layouts: sidebar::Layouts::load(&dir),
            pending_threads: Default::default(),
            labels: labels::Labels::default(),
            git: Default::default(),
            tabs: Vec::new(),
            active: 0,
            resizing: None,
            moving_pane: None,
            drop_split: None,
            hosts: saved.hosts,
            next_id: 1,
            tab_scroll: Default::default(),
            project_menu: None,
            plan_open: false,
            details_tab: None,
            switcher: None,
            prefix: None,
            recording,
            setup: None,
            args,
            dir,
            runtime,
            focus,
            composition: None,
            layout: Default::default(),
            selection: Default::default(),
        };
        app.labels.reload(app.dir.parent().unwrap());
        // Don't create a default thread before the user chooses a backend.
        if onboarding::first_run(&app.dir, &app.args, &saved.tabs)
            && std::env::var_os("RODER_FLASH_BACKGROUND").is_none()
        {
            app.show_setup(window, cx);
        } else if app.args.iter().any(|arg| arg == "resume") {
            let project = app.project_for(app.launch.clone());
            app.add(project, None, window, cx);
        } else if saved.tabs.is_empty() {
            app.open_project(app.launch.clone(), window, cx);
        } else {
            let mut selected = Vec::new();
            for tab in saved.tabs {
                let project = app.project_for(tab.target(&app.launch));
                if tab.selected {
                    selected.push((project, app.next_id));
                }
                app.add(project, Some(tab), window, cx);
            }
            for (project, id) in selected {
                app.project_mut(project).select_pane(id);
            }
            app.restore_panes(&saved.panes);
            let id = app.tabs[saved.active.min(app.tabs.len() - 1)].id;
            app.select_thread(id);
        }
        app
    }

    pub(crate) fn model_query(&self) -> Option<(&str, bool)> {
        let frame = self
            .tabs
            .iter()
            .find(|tab| tab.id == self.active)?
            .frame
            .as_ref()?;
        let palette = frame.palette.as_ref()?;
        (palette.filter.as_deref() == Some("models"))
            .then_some((&palette.query, palette.query_selected))
    }

    pub(crate) fn editor(&self) -> Option<&NativeViewState> {
        // The composer layout describes the draft, never the switcher query.
        if self.switcher.is_some() {
            return None;
        }
        self.tabs
            .iter()
            .find(|t| t.id == self.active)?
            .frame
            .as_deref()
            .filter(|f| f.panel.is_none() && f.palette.is_none())
    }
    fn leave_tab(&self) {
        // Queue after any mic click, even if its recording frame hasn't arrived.
        self.send(NativeInput::CancelDictation);
        if self.tabs.iter().any(|t| {
            t.id == self.active
                && t.frame
                    .as_ref()
                    .is_some_and(|f| f.composer_picker().is_some())
        }) {
            self.send(NativeInput::ClosePicker);
        }
    }
    fn add(
        &mut self,
        project_id: usize,
        saved: Option<SavedTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add_with_args(project_id, saved, self.args.clone(), window, cx);
    }

    fn add_with_args(
        &mut self,
        project_id: usize,
        saved: Option<SavedTab>,
        args: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.next_id;
        self.next_id += 1;
        let (mut surface, port) = NativeSurface::new();
        surface.supports_a2ui = true;
        surface.system_dark = Some(system_dark(window));
        let project = self.project_mut(project_id);
        let host = match &project.target {
            Target::Local(folder) => {
                surface.set_local_project(folder.clone());
                None
            }
            Target::Ssh(host) => Some(host.clone()),
        };
        let (history_refresh, history) = surface.thread_history();
        self.watch_history(id, history, cx);
        let mut created = saved.is_none();
        let tab = Tab::new(
            id,
            project_id,
            host.clone(),
            saved.clone(),
            Content::Chat {
                input: port.input,
                refresh: history_refresh,
            },
        );
        // New threads go first. Reopened ones keep their saved order.
        let index = if created { 0 } else { self.tabs.len() };
        self.tabs.insert(index, tab);
        self.select_thread(id);
        let handle = self.runtime.clone();
        let recording = self.recording.clone();
        let controller = crate::shutdown::track_controller(cx);
        let worker = self.runtime.spawn_blocking(move || {
            let _controller = controller;
            handle.block_on(roder::attach_desktop_tab(
                args,
                saved.map(|t| (t.backend, t.thread, t.location)),
                id == 1,
                surface,
                recording,
                id,
                host,
            ))
        });
        let mut frames = port.frames;
        cx.spawn(async move |this, cx| {
            while frames.changed().await.is_ok() {
                let frame = frames.borrow_and_update().clone();
                if this
                    .update(cx, |app, cx| {
                        if let (Some(recording), Some(f)) = (&app.recording, &frame)
                            && let Err(error) = recording.capture(id, f)
                        {
                            eprintln!("Recording desktop frame: {error}");
                        }
                        if let Some(tab) = app.tabs.iter_mut().find(|t| t.id == id) {
                            // Browse Threads can change the session on an existing surface.
                            let changed_session = frame.as_ref().is_some_and(|f| {
                                tab.frame.as_ref().is_none_or(|prev| {
                                    prev.session_thread_id != f.session_thread_id
                                        || prev.backend != f.backend
                                })
                            });
                            if changed_session
                                && !app.drafts.is_empty()
                                && let Some(f) = &frame
                                && f.composer.is_empty()
                                && f.attachments.is_empty()
                                && let Some(project) =
                                    app.projects.iter().find(|p| p.id == project_id)
                                && let Some(saved) = projects::take_draft(
                                    &mut app.drafts,
                                    &project.target,
                                    &f.backend,
                                    &f.session_thread_id,
                                )
                            {
                                tab.saved = Some(saved);
                                tab.restoring_draft = true;
                            }
                            let previous_alert = tab.alert();
                            let status_changed = tab.frame.as_ref().map(|f| f.working)
                                != frame.as_ref().map(|f| f.working);
                            let changed_title = tab.frame.as_ref().map(|f| &f.title)
                                != frame.as_ref().map(|f| &f.title);
                            fn selection(
                                f: &NativeViewState,
                            ) -> Option<(Option<&'static str>, usize, &str)>
                            {
                                let p = f.palette.as_ref()?;
                                if p.entries.is_empty() || p.picker == Some("effort") {
                                    return None;
                                }
                                Some((p.picker, p.selected, &p.query))
                            }
                            if let Some(next) = frame.as_deref().and_then(selection)
                                && tab.frame.as_deref().and_then(selection) != Some(next)
                            {
                                let (_, sel, _) = next;
                                tab.palette_scroll
                                    .scroll_to_item(sel, ScrollStrategy::Center);
                            }
                            // The first snapshot contains the server transcript. Restore the
                            // local draft once the saved thread has actually attached.
                            if tab.restoring_draft
                                && let (Some(f), Some(saved)) = (&frame, &tab.saved)
                            {
                                if f.session_thread_id == saved.thread
                                    && f.composer.is_empty()
                                    && changed_session
                                {
                                    tab.send(NativeInput::RestoreDraft {
                                        thread: saved.thread.clone(),
                                        text: saved.draft.clone(),
                                        paths: saved.images.clone(),
                                    });
                                } else {
                                    tab.restoring_draft = false;
                                }
                            }
                            let save = frame.as_ref().map(|f| SavedTab {
                                transcript_size: tab
                                    .saved
                                    .as_ref()
                                    .filter(|s| {
                                        s.thread == f.session_thread_id && s.backend == f.backend
                                    })
                                    .and_then(|s| s.transcript_size),
                                host: tab.host.clone(),
                                folder: None,
                                selected: false,
                                backend: f.backend.clone(),
                                completion: tab.completion_for(f),
                                location: f.location.clone(),
                                thread: f.session_thread_id.clone(),
                                images: if f.queue_edit.is_some() {
                                    Vec::new()
                                } else if tab.restoring_draft {
                                    tab.saved
                                        .as_ref()
                                        .map(|s| s.images.clone())
                                        .unwrap_or_default()
                                } else {
                                    f.attachments
                                        .iter()
                                        .filter_map(|(_, p, _)| p.clone())
                                        .collect()
                                },
                                draft: if f.queue_edit.is_some() {
                                    String::new()
                                } else if tab.restoring_draft {
                                    tab.saved
                                        .as_ref()
                                        .map(|s| s.draft.clone())
                                        .unwrap_or_default()
                                } else {
                                    f.composer.clone()
                                },
                            });
                            if save.is_some()
                                && let Some(host) = &tab.host
                                && !app.hosts.contains(host)
                            {
                                app.hosts.push(host.clone());
                            }
                            let changed = tab.saved != save;
                            if changed {
                                tab.saved = save;
                            }
                            if let Some(next) = &frame {
                                tab.update_transcript(
                                    next,
                                    (app.active == id).then_some(&mut app.selection),
                                );
                            }
                            if frame.as_ref().and_then(|f| f.composer_picker()) != Some("effort") {
                                tab.effort = Default::default();
                            }
                            tab.frame = frame;
                            let alert_changed = previous_alert != tab.alert();
                            let placed =
                                created.then(|| sidebar::ThreadKey::for_tab(tab)).flatten();
                            if changed_session && app.active_project_id() == project_id {
                                app.sidebar_cursor = None;
                            }
                            if let Some(key) = placed {
                                created = false;
                                app.place_new_thread(project_id, key, cx);
                            }
                            if changed {
                                app.persist();
                            }
                            if app.pane_visible(id)
                                || changed_title
                                || status_changed
                                || alert_changed
                            {
                                cx.notify();
                            }
                        }
                    })
                    .is_err()
                {
                    return;
                }
            }
            let result = worker.await.map_err(anyhow::Error::from).and_then(|r| r);
            let _ = this.update(cx, |app, cx| {
                if let Err(err) = result {
                    if let Some(tab) = app.tabs.iter_mut().find(|t| t.id == id) {
                        tab.error = Some(format!("{err:#}"));
                        let project = app.project_mut(project_id);
                        if project.history_owner == id {
                            project.loading = false;
                        }
                    }
                } else {
                    app.remove(id);
                }
                cx.notify();
            });
        })
        .detach();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(crate) fn send(&self, event: NativeInput) {
        self.send_to(self.active, event);
    }

    pub(crate) fn send_to(&self, id: usize, event: NativeInput) {
        if let Some(tab) = self.tabs.iter().find(|t| t.id == id) {
            tab.send(event);
        }
    }
    pub(crate) fn event(&self, event: Event) {
        self.send(NativeInput::Event(event));
    }
}

pub(crate) fn control(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    control_base(id, label).hover(|d| d.bg(rgba(0x88888830)))
}

// GPUI accepts one hover style per element. Filled buttons supply their own.
pub(crate) fn control_base(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_none()
        .rounded_md()
        .px_2()
        .py_1()
        .cursor_pointer()
        .text_size(px(crate::typography::UI))
        .line_height(px(20.))
        .child(label)
}
