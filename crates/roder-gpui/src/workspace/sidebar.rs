mod actions;
mod bookmarks;
pub(super) use bookmarks::BookmarkJump;
mod compact;
mod drag;
mod layout;
mod organize;
mod peek;
mod rows;

pub(in crate::workspace) use layout::{Bookmark, Layouts, RowCache, ThreadKey};
pub(super) use peek::Peek;
pub(super) use rows::{thread_details, with_thread_menu};

use super::alerts::Alert;
use super::*;
use crate::icons::{Icon, Tip, button};
use crate::theme::ChromeColors;
use crate::typography;
use roder_tui::{NativeThread, NativeThreadHistory};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const ROW: f32 = 30.;

pub(super) fn compact(window: &Window) -> bool {
    window.viewport_size().width < px(776.)
}

pub(super) fn dock_width(window: &Window) -> Pixels {
    (window.viewport_size().width * 0.23).clamp(px(218.), px(274.))
}

pub(super) struct Sidebar {
    pub width: Pixels,
    pub visible: Pixels,
    pub overlay: bool,
}

impl Workspace {
    pub(super) fn sidebar_docked_for(&self, id: usize) -> bool {
        self.projects
            .iter()
            .any(|project| project.id == id && self.open_sidebars.contains(&project.target))
    }

    fn slide_progress(&self) -> f32 {
        let target = if self.sidebar_visible { 1. } else { 0. };
        if let Some((start, from)) = self.sidebar_slide {
            let t = (start.elapsed().as_secs_f32() / 0.16).min(1.);
            target + (from - target) * (1. - t).powi(3)
        } else {
            target
        }
    }

    pub(super) fn sidebar_layout(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Sidebar {
        let narrow = compact(window);
        if self.sidebar_compact != narrow {
            self.sidebar_compact = narrow;
            self.sidebar_visible = !narrow && self.sidebar_docked_for(self.active_project_id());
            self.prefix = None;
            self.sidebar_slide = None;
            self.sidebar_cursor = None;
            self.dismiss_peek(cx);
            if self.sidebar_focus.is_focused(window) {
                window.focus(&self.focus, cx);
            }
            if self.sidebar_visible {
                self.refresh_history();
                self.reveal_selection();
            }
        }
        let progress = self.slide_progress();
        if progress > 0. && progress < 1. {
            window.request_animation_frame();
        } else {
            self.sidebar_slide = None;
        }
        let width = dock_width(window);
        Sidebar {
            width,
            visible: width * progress,
            overlay: compact(window),
        }
    }

    pub(super) fn toggle_sidebar(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.prefix = None;
        self.sidebar_cursor = None;
        self.composition = None;
        self.dismiss_peek(cx);
        self.sidebar_slide = (!cx.reduce_motion()).then(|| (Instant::now(), self.slide_progress()));
        self.sidebar_visible = !self.sidebar_visible;
        self.switcher = None;
        if self.sidebar_visible {
            self.refresh_history();
            self.reveal_selection();
        }
        if self.compact_threads() {
            w.focus(&self.sidebar_focus, cx);
        } else {
            w.focus(&self.focus, cx);
        }
        // The narrow drawer and the hover preview are temporary.
        if !self.sidebar_compact
            && let Some(project) = self
                .projects
                .iter()
                .find(|p| p.id == self.active_project_id())
        {
            self.open_sidebars
                .retain(|target| target != &project.target);
            if self.sidebar_visible {
                self.open_sidebars.push(project.target.clone());
            }
            self.persist();
        }
        cx.notify();
    }

    pub(super) fn refresh_visible_history(&mut self) {
        // Claim the surface's initial result before its first frame arrives,
        // even when the sidebar is closed. Later selections can reuse history
        // until a view that shows it becomes visible.
        if self.sidebar_visible
            || self
                .tabs
                .iter()
                .any(|t| t.id == self.active && t.frame.as_deref().is_none_or(Self::shows_welcome))
        {
            self.refresh_history();
        }
    }

    pub(super) fn refresh_history(&mut self) {
        let Some(tab) = self
            .tabs
            .iter()
            .find(|t| t.id == self.active && t.error.is_none())
        else {
            return;
        };
        let id = tab.id;
        tab.history_refresh.request();
        let project = self.project_mut(tab.project_id);
        project.history_owner = id;
        project.loading = true;
        project.error = None;
    }

    pub(super) fn watch_history(
        &self,
        id: usize,
        mut results: tokio::sync::watch::Receiver<NativeThreadHistory>,
        cx: &Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            while results.changed().await.is_ok() {
                let result = results.borrow_and_update().clone();
                if this
                    .update(cx, |app, cx| {
                        if let Some(Ok(threads)) = &result {
                            app.sync_home(id, threads, cx);
                        }
                        let Some(index) = app.projects.iter().position(|p| p.history_owner == id)
                        else {
                            return;
                        };
                        // A refresh can reorder the history between moving keyboard
                        // focus and opening the label menu. Follow the thread itself.
                        let p = &app.projects[index];
                        let active = app.active_project_id() == p.id;
                        let cursor = app.sidebar_cursor.filter(|_| active).and_then(|i| {
                            let row = *app.thread_rows(p).get(i)?;
                            app.row_key(p, row)
                        });
                        let p = &mut app.projects[index];
                        p.loading = result.is_none();
                        match result {
                            Some(Ok(threads)) => {
                                p.history =
                                    app.thread_layouts.get(&p.target).visible_history(threads);
                                p.error = None;
                            }
                            Some(Err(message)) => p.error = Some(message),
                            None => p.history = Default::default(),
                        }
                        if active {
                            let p = &app.projects[index];
                            app.sidebar_cursor = cursor.and_then(|key| {
                                app.thread_rows(p)
                                    .iter()
                                    .position(|row| app.row_key(p, *row).as_ref() == Some(&key))
                            });
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn attached_thread(&self, project: usize, thread: &NativeThread) -> Option<&Tab> {
        self.tabs.iter().find(|t| {
            t.project_id == project
                && t.saved
                    .as_ref()
                    .is_some_and(|s| s.thread == thread.id && s.backend == thread.backend)
        })
    }

    pub(super) fn open_history_thread(
        &mut self,
        project: usize,
        thread: &NativeThread,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_project_id() != project {
            return;
        }
        if let Some(t) = self.attached_thread(project, thread) {
            self.open_thread_row(t.id, w, cx);
            return;
        }
        let target = self.project_mut(project).target.clone();
        let host = match &target {
            Target::Ssh(host) => Some(host.clone()),
            Target::Local(_) => None,
        };
        let saved = projects::take_draft(&mut self.drafts, &target, &thread.backend, &thread.id)
            .unwrap_or_else(|| SavedTab {
                thread: thread.id.clone(),
                backend: thread.backend.clone(),
                completion: Default::default(),
                host,
                folder: None,
                selected: false,
                location: roder_tui::NativeTabLocation::Thread,
                draft: String::new(),
                images: Vec::new(),
            });
        self.add(project, Some(saved), w, cx);
        self.persist();
        self.hide_compact_sidebar(w, cx);
    }

    pub(super) fn hide_compact_sidebar(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_peek(cx);
        if self.sidebar_visible && compact(w) {
            self.toggle_sidebar(w, cx);
        }
    }

    pub(super) fn thread_pane(
        &self,
        p: &Project,
        layout: &Sidebar,
        c: ChromeColors,
        cx: &Context<Self>,
    ) -> Div {
        let pane = self
            .pane_contents(p, false, c, cx)
            .id("thread-pane")
            .role(Role::Group)
            .aria_label("Project threads")
            .aria_description("Arrow keys move between threads. Shift F10 opens thread actions.")
            .track_focus(&self.sidebar_focus)
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .on_key_down(cx.listener(Self::sidebar_key_down))
            .absolute()
            .right_0()
            .top_0()
            .bottom_0()
            .w(layout.width)
            .occlude()
            .bg(c.panel)
            .border_r_1()
            .border_color(c.border);
        div()
            .relative()
            .overflow_hidden()
            .flex_none()
            .w(layout.visible)
            .h_full()
            .child(pane)
    }

    fn floating_thread_pane(&self, p: &Project, c: ChromeColors, cx: &Context<Self>) -> Div {
        self.pane_contents(p, true, c, cx)
            .relative()
            .w(px(peek::PANE_WIDTH))
            .max_w_full()
            .max_h_full()
            .rounded(px(16.))
            .overflow_hidden()
            .border_1()
            .border_color(c.border.blend(c.ink.opacity(0.09)))
            .bg(c.panel.blend(c.ink.opacity(0.035)))
            .shadow_lg()
    }

    fn pane_contents(
        &self,
        p: &Project,
        floating: bool,
        c: ChromeColors,
        cx: &Context<Self>,
    ) -> Div {
        let (count, list) = self.thread_list(p, c, cx);
        let action = if floating {
            "Dock threads"
        } else {
            "Collapse threads"
        };
        let local = matches!(p.target, Target::Local(_));
        let extra = if p.error.is_some() { 34. } else { 0. } + if local { ROW } else { 0. };
        div()
            .flex()
            .flex_col()
            .when(floating, |d| {
                d.h(px(92. + extra + ROW * count.clamp(1, 11) as f32))
            })
            .text_color(c.ink)
            .px_2()
            .pb_2()
            .child(
                div()
                    .h(px(46.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .pl_2()
                    .pr_1()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(typography::UI))
                            .min_w_0()
                            .truncate()
                            .child(if floating {
                                p.label()
                            } else {
                                "Threads".into()
                            }),
                    )
                    .child(
                        button(
                            "refresh-history",
                            Icon::Refresh,
                            "Refresh threads",
                            "Refresh project threads",
                            c,
                        )
                        .size(px(26.))
                        .opacity(if p.loading { 0.4 } else { 0.7 })
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.refresh_history();
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            if floating {
                                "peek-new-thread"
                            } else {
                                "new-tab"
                            },
                            Icon::Plus,
                            "New thread",
                            crate::input::shortcut("New thread (⌘T)", "New thread (Ctrl+T)"),
                            c,
                        )
                        .on_click(cx.listener(|app, _, w, cx| {
                            app.new_tab(w, cx);
                            app.hide_compact_sidebar(w, cx);
                        })),
                    )
                    .child(
                        button(
                            "dock-threads",
                            Icon::Sidebar,
                            action,
                            format!("{action} ({}B)", crate::input::shortcut("⌘", "Ctrl+")),
                            c,
                        )
                        .aria_keyshortcuts(crate::input::shortcut("Meta+B", "Control+B"))
                        .size(px(26.))
                        .on_click(cx.listener(|app, _, w, cx| app.toggle_sidebar(w, cx))),
                    ),
            )
            .when(local, |d| d.child(self.project_entry(p, c, cx)))
            .child(list)
            .when_some(p.error.clone(), |d, error| {
                d.child(
                    control("retry-history", "Retry loading threads")
                        .tooltip(move |_, cx| cx.new(|_| Tip(error.clone(), c)).into())
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.refresh_history();
                            cx.notify();
                        })),
                )
            })
            .child(
                div()
                    .id("browse-history")
                    .role(Role::Button)
                    .aria_label("Browse threads")
                    .h(px(36.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .rounded_md()
                    .text_size(px(typography::UI))
                    .text_color(c.muted)
                    .cursor_pointer()
                    .hover(|d| d.bg(c.selected.opacity(0.5)).text_color(c.ink))
                    .child(Icon::Threads.draw(c.muted))
                    .child("Browse threads")
                    .on_click(cx.listener(|app, _, w, cx| {
                        app.hide_compact_sidebar(w, cx);
                        app.send(NativeInput::Threads)
                    })),
            )
    }
}

pub(super) fn elapsed(timestamp: i64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let minutes = now.saturating_sub(timestamp.max(0) as u64) / 60;
    match minutes {
        0 => "now".into(),
        1..60 => format!("{minutes}m"),
        60..1440 => format!("{}h", minutes / 60),
        _ => format!("{}d", minutes / 1440),
    }
}
