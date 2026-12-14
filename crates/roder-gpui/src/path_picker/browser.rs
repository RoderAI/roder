use super::*;
use crate::{
    icons::{Icon, button},
    typography,
    workspace::{control, control_base},
};
use std::ops::Range;
use tokio::sync::oneshot::Sender;

pub(super) struct Browser {
    purpose: Purpose,
    directory: PathBuf,
    items: Vec<Entry>,
    selected: Vec<PathBuf>,
    cursor: Option<usize>,
    hidden: bool,
    error: Option<String>,
    loading: Option<Task<()>>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    colors: ChromeColors,
    send: Option<Sender<Vec<PathBuf>>>,
}

impl Browser {
    pub(super) fn new(
        purpose: Purpose,
        start: PathBuf,
        colors: ChromeColors,
        send: Sender<Vec<PathBuf>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        let mut browser = Self {
            purpose,
            directory: start.clone(),
            colors,
            send: Some(send),
            focus,
            items: Vec::new(),
            selected: Vec::new(),
            cursor: None,
            hidden: false,
            error: None,
            loading: None,
            scroll: Default::default(),
        };
        browser.visit(start, cx);
        browser
    }

    fn visit(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.directory = path.clone();
        self.items.clear();
        self.selected.clear();
        self.cursor = None;
        self.error = None;
        self.scroll = Default::default();
        let (purpose, hidden) = (self.purpose, self.hidden);
        // A network volume or large repo must not stall the composer. Replacing
        // this task cancels delivery of any obsolete listing.
        let listing = cx
            .background_executor()
            .spawn(async move { entries(&path, purpose, hidden) });
        self.loading = Some(cx.spawn(async move |this, cx| {
            let result = listing.await;
            let _ = this.update(cx, |browser, cx| {
                browser.loading = None;
                match result {
                    Ok(items) => browser.items = items,
                    Err(err) => browser.error = Some(err.to_string()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn up(&mut self, cx: &mut Context<Self>) {
        if let Some(parent) = self.directory.parent() {
            self.visit(parent.to_owned(), cx);
        }
    }

    fn can_submit(&self) -> bool {
        self.error.is_none()
            && (!self.selected.is_empty()
                || (self.purpose != Purpose::Attachments && self.loading.is_none()))
    }

    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit() {
            return;
        }
        let mut paths = self.selected.clone();
        if paths.is_empty() && self.purpose != Purpose::Attachments {
            paths.push(self.directory.clone());
        }
        match validated(self.purpose, paths) {
            Ok(paths) => {
                if let Some(send) = self.send.take() {
                    let _ = send.send(paths);
                }
                w.remove_window();
            }
            Err(error) => {
                self.error = Some(error.into());
                cx.notify();
            }
        }
    }

    fn pick(&mut self, index: usize, extend: bool, cx: &mut Context<Self>) {
        let Some(entry) = self.items.get(index) else {
            return;
        };
        if entry.directory && (!extend || self.purpose != Purpose::Projects) {
            self.visit(entry.path.clone(), cx);
            return;
        }
        self.cursor = Some(index);
        self.error = None;
        if !extend {
            self.selected.clear();
        }
        if let Some(i) = self.selected.iter().position(|p| *p == entry.path) {
            self.selected.remove(i);
        } else {
            self.selected.push(entry.path.clone());
        }
        cx.notify();
    }

    fn import(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if let [path] = paths.as_slice()
            && path.is_dir()
        {
            self.visit(path.clone(), cx);
            return;
        }
        match validated(self.purpose, paths) {
            Ok(paths) => {
                self.selected = paths;
                self.cursor = None;
                self.error = None;
            }
            Err(msg) => {
                self.selected.clear();
                self.cursor = None;
                self.error = Some(msg.into());
            }
        }
        cx.notify();
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let cmd = k.modifiers.secondary(cx);
        match k.key.as_str() {
            "escape" => w.remove_window(),
            "w" if cmd => w.remove_window(),
            "up" if cmd => self.up(cx),
            "backspace" => self.up(cx),
            "." if cmd && k.modifiers.shift => {
                self.hidden = !self.hidden;
                self.visit(self.directory.clone(), cx);
            }
            "v" if cmd => {
                if let Some(item) = cx.read_from_clipboard() {
                    if let Some(paths) = item.entries().iter().find_map(|entry| match entry {
                        ClipboardEntry::ExternalPaths(paths) => Some(paths.paths().to_vec()),
                        _ => None,
                    }) {
                        self.import(paths, cx);
                    } else if let Some(text) = item.text().filter(|text| !text.is_empty()) {
                        self.import(
                            vec![pasted_path(
                                &text,
                                &self.directory,
                                std::env::home_dir().as_deref(),
                            )],
                            cx,
                        );
                    }
                }
            }
            "up" | "down" if !self.items.is_empty() => {
                let last = self.items.len() - 1;
                let next = if k.key == "up" {
                    self.cursor.map_or(last, |i| i.saturating_sub(1))
                } else {
                    self.cursor.map_or(0, |i| (i + 1).min(last))
                };
                self.cursor = Some(next);
                self.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
                cx.notify();
            }
            "space" if let Some(i) = self.cursor => self.pick(i, true, cx),
            "enter" => {
                if !cmd
                    && self.selected.is_empty()
                    && let Some(i) = self.cursor
                {
                    let directory = self.items[i].directory;
                    self.pick(i, false, cx);
                    if directory {
                        return;
                    }
                }
                self.submit(w, cx);
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    fn row(&self, i: usize, cx: &Context<Self>) -> impl IntoElement + use<> {
        let item = &self.items[i];
        let c = self.colors;
        let marked = self.selected.contains(&item.path);
        let icon = if item.directory {
            Icon::Folder
        } else {
            Icon::File
        };
        div()
            .id(("flash-path", i))
            .role(Role::Button)
            .aria_label(item.name.clone())
            .flex()
            .items_center()
            .h(px(32.))
            .w_full()
            .px_2()
            .gap_2()
            .rounded_md()
            .border_1()
            .border_color(transparent_black())
            .when(self.cursor == Some(i), |d| d.border_color(c.muted))
            .when(marked, |d| {
                d.bg(c.selected)
                    .text_color(c.selected_ink)
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .cursor_pointer()
            .hover(|d| d.bg(c.ink.opacity(0.08)))
            .child(icon.draw(c.muted))
            .child(div().flex_1().min_w_0().truncate().child(item.name.clone()))
            .when(marked, |d| d.child(Icon::Check.draw(c.selected_ink)))
            .when(item.directory, |d| d.child(Icon::Chevron.draw(c.muted)))
            .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
                app.pick(i, e.modifiers().platform, cx)
            }))
    }
}

impl Render for Browser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        let controls = crate::titlebar::controls(window, c, cx);
        let files = self.purpose == Purpose::Attachments;
        let description = match self.selected.as_slice() {
            [] => crate::input::shortcut(
                "Paste a path with ⌘V or drop it here",
                "Paste a path with Ctrl+V or drop it here",
            )
            .to_owned(),
            [path] => path.display().to_string(),
            paths => format!("{} selected", paths.len()),
        };
        let list = uniform_list(
            "flash-paths",
            self.items.len(),
            cx.processor(|app, range: Range<usize>, _, cx| {
                range.map(|i| app.row(i, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0()
        .w_full();
        div()
            .size_full()
            .flex()
            .flex_col()
            .p_3()
            .gap_2()
            .bg(c.panel)
            .text_color(c.ink)
            .text_size(px(typography::PRIMARY))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_drop(cx.listener(|app, paths: &ExternalPaths, _, cx| {
                app.import(paths.paths().to_vec(), cx)
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .children(controls.left)
                    .child(
                        button(
                            "parent",
                            Icon::Up,
                            "Parent folder",
                            crate::input::shortcut("Parent folder  ⌘↑", "Parent folder  Ctrl+↑"),
                            c,
                        )
                        .on_click(cx.listener(|app, _, _, cx| app.up(cx))),
                    )
                    .child(
                        control("home", "Home").on_click(cx.listener(|app, _, _, cx| {
                            if let Some(home) = std::env::home_dir() {
                                app.visit(home, cx);
                            }
                        })),
                    )
                    .child(
                        crate::conversation::label(
                            "picker-directory",
                            self.directory.display().to_string(),
                        )
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .map(|area| crate::titlebar::drag_area(area, window))
                        .text_color(c.muted),
                    )
                    .children(controls.right),
            )
            .child(div().h(px(1.)).bg(c.border))
            .when(self.items.is_empty(), |d| {
                d.child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(c.muted)
                        .child(if self.loading.is_some() {
                            "Loading…"
                        } else if self.error.is_some() {
                            "Folder unavailable"
                        } else if files {
                            "Empty folder"
                        } else {
                            "No subfolders"
                        }),
                )
            })
            .when(!self.items.is_empty(), |d| d.child(list))
            .child(div().h(px(1.)).bg(c.border))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        crate::conversation::label(
                            "picker-status",
                            self.error.clone().unwrap_or(description),
                        )
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(typography::UI))
                        .text_color(c.muted),
                    )
                    .child(
                        control("cancel", "Cancel")
                            .on_click(cx.listener(|_, _, w, _| w.remove_window())),
                    )
                    .child(
                        control_base("confirm", if files { "Add files" } else { "Open folder" })
                            .bg(c.ink)
                            .text_color(c.panel)
                            .when(self.can_submit(), |button| {
                                button
                                    .hover(|d| d.bg(c.ink.opacity(0.85)))
                                    .on_click(cx.listener(|app, _, w, cx| app.submit(w, cx)))
                            })
                            .when(!self.can_submit(), |button| {
                                button
                                    .opacity(0.45)
                                    .cursor_default()
                                    .aria_description("Unavailable")
                            }),
                    ),
            )
            .children(crate::titlebar::resize_edges(window))
    }
}
