mod appearance;
pub(super) use appearance::Surface;
mod jump;
pub(super) use jump::{priority as thread_priority, status as thread_status};
pub(super) mod menu;
mod strip;

use super::labels::Label;
use super::*;
use crate::icons::{Icon, Tip, button};
use crate::theme::ChromeColors;
use crate::typography;

impl Tab {
    pub(super) fn new(
        id: usize,
        project_id: usize,
        host: Option<String>,
        saved: Option<SavedTab>,
        content: Content,
    ) -> Self {
        Self {
            id,
            project_id,
            host,
            content,
            effort: Default::default(),
            frame: None,
            error: None,
            disclosures: Default::default(),
            surfaces: Default::default(),
            history: Default::default(),
            palette_scroll: Default::default(),
            chat_scroll: ListState::new(0, ListAlignment::Top, px(250.)),
            restoring_draft: saved
                .as_ref()
                .is_some_and(|s| !s.draft.is_empty() || !s.images.is_empty()),
            saved,
        }
    }

    pub(super) fn is_terminal(&self) -> bool {
        matches!(self.content, Content::Terminal { .. })
    }

    pub(super) fn input(&self) -> Option<&mpsc::UnboundedSender<NativeInput>> {
        match &self.content {
            Content::Chat { input, .. } => Some(input),
            Content::Terminal { .. } => None,
        }
    }

    pub(super) fn send(&self, event: NativeInput) -> bool {
        self.input().is_some_and(|input| input.send(event).is_ok())
    }

    pub(super) fn title(&self) -> String {
        if let Content::Terminal { title, .. } = &self.content {
            return title.label(self.id);
        }
        if self.error.is_some() {
            return "Connection failed".into();
        }
        let Some(frame) = &self.frame else {
            return "Opening thread…".into();
        };
        if matches!(frame.title.as_str(), "New thread" | "Untitled thread") {
            let text = frame
                .messages
                .iter()
                .find(|m| m.role == "You")
                .map_or(frame.composer.as_str(), |m| m.text.as_str());
            if let Some(line) = text.trim().lines().next() {
                return line.chars().take(120).collect();
            }
        }
        frame.title.clone()
    }
}

struct MovingProject(usize);

fn dropped_projects(paths: &[PathBuf]) -> impl Iterator<Item = Target> + '_ {
    paths
        .iter()
        .filter(|path| path.is_dir())
        .cloned()
        .map(Target::local)
}

struct StripStyle {
    active_id: usize,
    focused: bool,
    show_shortcuts: bool,
    colors: ChromeColors,
    surface: appearance::Surface,
    max_width: Pixels,
}

struct DragPreview {
    label: String,
    color: Option<Label>,
    remote: bool,
    colors: ChromeColors,
    width: Pixels,
}

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let surface = appearance::Surface::new(self.colors, self.color);
        div()
            .relative()
            .w(self.width)
            .h(px(crate::titlebar::GROUP_HEIGHT))
            .px(px(9.))
            .flex()
            .items_center()
            .gap(px(3.))
            .rounded_full()
            .text_color(surface.ink)
            .text_size(px(typography::UI))
            .font_weight(FontWeight::SEMIBOLD)
            .child(surface.pill())
            .child(appearance::badge(
                self.remote,
                None,
                surface.ink,
                surface.badge_backdrop(),
                self.color,
            ))
            .child(div().min_w_0().truncate().child(self.label.clone()))
    }
}

impl Workspace {
    #[cfg(any(target_os = "linux", windows))]
    pub(super) fn disconnect_tabs_on_close(window: &Window, cx: &Context<Self>) {
        // GPUI can retain the workspace after a native window close. Drop the
        // controller senders without removing tabs from the saved session.
        let workspace = cx.weak_entity();
        let id = window.window_handle().window_id();
        cx.on_window_closed(move |cx, closed| {
            if closed == id {
                let _ = workspace.update(cx, |app, _| app.tabs.clear());
            }
        })
        .detach();
    }

    pub(super) fn move_active_project(&mut self, step: isize, cx: &mut Context<Self>) {
        self.move_project_by(self.active_project_id(), step, cx);
    }

    fn move_project_by(&mut self, current: usize, step: isize, cx: &mut Context<Self>) {
        if let Some(i) = self.projects.iter().position(|p| p.id == current) {
            let target = (i as isize + step).rem_euclid(self.projects.len() as isize) as usize;
            self.move_project(current, self.projects[target].id, cx);
        }
    }

    pub(super) fn tab_bar(
        &self,
        c: ChromeColors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let c = self.titlebar.colors(c);
        let controls = crate::titlebar::controls(window, c, cx);
        let fps = cx.has_global::<crate::app_menu::ShowFps>();
        let available = window.viewport_size().width
            - controls.width
            - px(crate::titlebar::leading_inset(window.is_fullscreen()))
            - px(if fps { 76. } else { 0. })
            - self.titlebar.group_padding() * 4.;
        let available = available - px(28.);
        let plan = self.plan_button(available, c, cx);
        let available = available - plan.as_ref().map_or(px(0.), |(width, _)| *width);
        let splits = available >= px(385.)
            && !self
                .projects
                .iter()
                .any(|p| p.selected == self.active && p.is_split());
        let available = available - px(if splits { 54. } else { 0. });
        let compact = available < px(488.);
        let tiny = available < px(308.);
        let strip = self.project_strip(c, window, cx, tab_width(available));
        let navigation = self
            .titlebar
            .group(c)
            .child(self.sidebar_button(c, cx))
            .when(!tiny, |bar| {
                bar.child(
                    control("switcher", crate::input::shortcut("⌘ K", "Ctrl+K"))
                        .aria_label("Switch projects, threads or SSH hosts")
                        .aria_keyshortcuts(crate::input::shortcut("Meta+K", "Control+K"))
                        .tooltip(move |_, cx| {
                            cx.new(|_| {
                                Tip(
                                    crate::input::shortcut(
                                        "Switch projects, threads or SSH hosts (⌘K)",
                                        "Switch projects, threads or SSH hosts (Ctrl+K)",
                                    )
                                    .into(),
                                    c,
                                )
                            })
                            .into()
                        })
                        .text_color(c.muted)
                        .rounded_full()
                        .on_click(cx.listener(|app, _, w, cx| app.open_switcher(w, cx))),
                )
            });
        let new_tab = !self.sidebar_visible && available >= px(250.);
        let actions = self
            .titlebar
            .group(c)
            .when(splits, |bar| bar.child(self.split_buttons(c, cx)))
            .child(
                button(
                    "terminal",
                    Icon::Terminal,
                    "New terminal",
                    "New terminal (Ctrl+`)",
                    c,
                )
                .on_click(cx.listener(|app, _, w, cx| app.new_terminal(None, w, cx))),
            )
            .when(new_tab, |bar| {
                bar.child(
                    button(
                        "new-tab",
                        Icon::Plus,
                        "New thread",
                        crate::input::shortcut("New thread (⌘T)", "New thread (Ctrl+T)"),
                        c,
                    )
                    .on_click(cx.listener(|app, _, w, cx| app.new_tab(w, cx))),
                )
            })
            .when(!compact, |bar| {
                bar.child(
                    button(
                        "open-folder",
                        Icon::Folder,
                        "Open Folder",
                        crate::input::shortcut(
                            "Open folder (⌘O) or drop folders on the tab bar",
                            "Open folder (Ctrl+O) or drop folders on the tab bar",
                        ),
                        c,
                    )
                    .on_click(cx.listener(|app, _, w, cx| app.open_folder(w, cx))),
                )
                .child(
                    button(
                        "bookmarks",
                        Icon::Bookmarks,
                        "Bookmarks",
                        "Bookmarked projects",
                        c,
                    )
                    .on_click(cx.listener(|app, _, w, cx| app.open_bookmarks(w, cx))),
                )
                .child(
                    button(
                        "commands",
                        Icon::Commands,
                        "Commands",
                        crate::input::shortcut("Commands (⌃⇧K)", "Commands (Ctrl+Shift+K)"),
                        c,
                    )
                    .on_click(cx.listener(|app, _, _, _| app.send(NativeInput::Commands))),
                )
            })
            .when_some(plan, |bar, (_, button)| bar.child(button));
        let controls = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .w_full()
            .h_full()
            .pl(px(crate::titlebar::leading_inset(window.is_fullscreen())))
            .pr_2()
            .on_drop(cx.listener(|app, paths: &ExternalPaths, window, cx| {
                for project in dropped_projects(paths.paths()) {
                    app.open_project(project, window, cx);
                }
            }))
            .children(controls.left)
            .child(navigation)
            .child(strip)
            .when(fps, |bar| bar.child(super::fps::badge(c, window, cx)))
            .child(actions)
            .children(controls.right);
        self.titlebar.wrap(controls, c)
    }

    fn project_tab(&self, index: usize, style: &StripStyle, cx: &Context<Self>) -> Stateful<Div> {
        let project = &self.projects[index];
        let id = project.id;
        let active = id == style.active_id;
        let c = style.colors;
        let surface = style.surface;
        let label = project.tab_label(&self.projects);
        let color = self.project_color(id);
        let detail = project.detail();
        let alert = self.alert_target(Some(id));
        let working = self
            .tabs
            .iter()
            .any(|tab| tab.project_id == id && tab.frame.as_ref().is_some_and(|f| f.working));
        let bookmarked = project.bookmarked;
        let (icon, action) = if bookmarked {
            (Icon::Bookmarked, "Remove bookmark")
        } else {
            (Icon::Bookmark, "Bookmark project")
        };
        let bookmark_tip = if active {
            format!(
                "{action} ({})",
                crate::input::shortcut("⇧⌘B", "Ctrl+Shift+B")
            )
        } else {
            action.into()
        };
        let close_tip = if active {
            crate::input::shortcut("Close project (⌘⇧W)", "Close project (Ctrl+Shift+W)")
        } else {
            "Close project"
        };
        let remote = matches!(project.target, Target::Ssh(_));
        let ink = if active { surface.ink } else { c.ink };
        let separator = !active && index > 0 && self.projects[index - 1].id != style.active_id;
        let controls = ChromeColors { ink, ..c };
        let scroll = self.tab_scroll.clone();
        let preview = label.clone();
        let mut description = detail.clone();
        if let Some(color) = color {
            description.push_str(&format!(" · {} label", color.name()));
        }
        if bookmarked {
            description.push_str(" · Bookmarked");
        }
        if let Some((_, status)) = alert {
            description.push_str(" · ");
            description.push_str(status.label());
        } else if working {
            description.push_str(" · Working");
        }
        let number = if index < 8 {
            Some(index + 1)
        } else if index + 1 == self.projects.len() {
            Some(9)
        } else {
            None
        };
        if let Some(n) = number {
            description.push_str(&format!(" · {}{n}", crate::input::shortcut("⌘", "Ctrl+")));
        }
        let workspace = cx.weak_entity();
        div()
            .id(("tab", id))
            .role(Role::Tab)
            .aria_selected(active)
            .aria_label(label.clone())
            .aria_description(description)
            .when(active && style.focused, |d| d.aria_active_descendant())
            .when_some(number, |d, n| {
                d.aria_keyshortcuts(format!(
                    "{}{n}",
                    crate::input::shortcut("Meta+", "Control+")
                ))
            })
            .hoverable_tooltip(move |window, cx| {
                jump::picker(workspace.clone(), id, detail.clone(), c, window, cx)
            })
            .tooltip_show_delay(std::time::Duration::from_millis(280))
            .group("project-tab")
            .relative()
            .h(px(crate::titlebar::GROUP_HEIGHT))
            .min_w(px(144.).min(style.max_width))
            .max_w(style.max_width)
            .flex_none()
            .pl(px(8.))
            .pr(px(5.))
            .gap(px(3.))
            .flex()
            .items_center()
            .cursor_pointer()
            .rounded_full()
            .text_color(c.muted)
            .when(active, |d| {
                d.font_weight(FontWeight::SEMIBOLD)
                    .text_color(ink)
                    .child(surface.selected(id))
                    .when(style.focused, |d| {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded_full()
                                .border_1()
                                .border_color(surface.focus),
                        )
                    })
            })
            .when(!active, |d| {
                d.hover(|d| d.bg(c.ink.opacity(0.065)).text_color(ink))
            })
            .when(separator, |d| d.child(appearance::divider(c)))
            .child(appearance::badge(
                remote,
                number.filter(|_| style.show_shortcuts),
                ink,
                if active {
                    surface.badge_backdrop()
                } else {
                    appearance::track(c)
                },
                color,
            ))
            .child(
                div()
                    .flex_grow(1.)
                    .min_w_0()
                    .truncate()
                    .text_size(px(typography::UI))
                    .child(label),
            )
            .when_some(alert, |d, (tab, status)| {
                d.child(status.project_button(tab, active, c, cx))
            })
            .when(working && alert.is_none(), |d| {
                d.child(super::activity::Activity(ink))
            })
            .child(
                button(("bookmark-tab", id), icon, action, bookmark_tip, controls)
                    .size(px(22.))
                    .when(!active && !bookmarked, |d| {
                        d.invisible().group_hover("project-tab", |d| d.visible())
                    })
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.toggle_bookmark(id, cx);
                    })),
            )
            .child(
                button(
                    ("close-tab", id),
                    Icon::Close,
                    "Close project",
                    close_tip,
                    controls,
                )
                .size(px(22.))
                .when(!active, |d| {
                    d.invisible().group_hover("project-tab", |d| d.visible())
                })
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.close_project(id, w, cx);
                })),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &MouseDownEvent, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    app.prefix = None;
                    app.project_menu = Some(menu::Open::new(id, event.position));
                    cx.notify();
                }),
            )
            .on_drag(MovingProject(id), move |_, _, _, cx| {
                let width = scroll
                    .bounds_for_item(index)
                    .map_or(px(144.), |b| b.size.width);
                cx.new(|_| DragPreview {
                    label: preview.clone(),
                    color,
                    remote,
                    colors: c,
                    width,
                })
            })
            .drag_over::<MovingProject>(move |d, dragged, _, _| {
                if dragged.0 != id {
                    d.bg(c.selected)
                        .text_color(c.selected_ink)
                        .border_color(surface.focus)
                } else {
                    d
                }
            })
            .on_drop(cx.listener(move |app, dragged: &MovingProject, _, cx| {
                if dragged.0 != id {
                    app.move_project(dragged.0, id, cx);
                }
            }))
            .on_click(cx.listener(move |app, _, w, cx| app.activate_project(id, w, cx)))
    }
}

// Leave room for the titlebar buttons, their gaps and the window drag area.
// Folder, bookmark and command actions move into ⌘K at narrow widths.
fn tab_width(available: Pixels) -> Pixels {
    let reserved = if available >= px(488.) {
        270.
    } else if available >= px(308.) {
        166.
    } else if available >= px(250.) {
        112.
    } else {
        78.
    };
    (available - px(reserved)).clamp(px(112.), px(228.))
}

#[cfg(test)]
mod tests {
    use super::{Target, dropped_projects, tab_width};
    use gpui::px;

    #[test]
    fn compact_tab_fits_with_and_without_the_fps_counter() {
        assert_eq!(tab_width(px(420. - 84.)), px(170.));
        assert_eq!(tab_width(px(420. - 84. - 76.)), px(148.));
        assert_eq!(tab_width(px(1080.)), px(228.));
    }

    #[test]
    fn tab_bar_opens_only_dropped_directories_in_order() {
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("A Project");
        let file = root.path().join("notes.txt");
        let second = root.path().join("B");
        std::fs::create_dir(&first).unwrap();
        std::fs::write(&file, "notes").unwrap();
        std::fs::create_dir(&second).unwrap();
        let drops = [
            first.clone(),
            file,
            root.path().join("missing"),
            second.clone(),
        ];
        assert_eq!(
            dropped_projects(&drops).collect::<Vec<_>>(),
            [Target::local(first), Target::local(second)]
        );
    }
}
