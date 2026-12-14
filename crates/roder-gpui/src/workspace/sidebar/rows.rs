use super::layout::{Bookmark, Row};
use super::*;

impl Workspace {
    pub(super) fn thread_list(
        &self,
        project: &Project,
        c: ChromeColors,
        cx: &Context<Self>,
    ) -> (usize, UniformList) {
        let rows = self.thread_rows(project);
        let count = rows.len();
        let id = project.id;
        let list = uniform_list(
            ("project-threads", id),
            count,
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                let Some(p) = app.projects.iter().find(|p| p.id == id) else {
                    return Vec::new();
                };
                range
                    .map(|i| app.thread_row(p, i, rows[i], c, cx))
                    .collect()
            }),
        )
        .track_scroll(&project.scroll)
        .flex_1()
        .min_h_0()
        .w_full();
        (count, list)
    }

    fn thread_row(
        &self,
        p: &Project,
        index: usize,
        row: Row,
        c: ChromeColors,
        cx: &Context<Self>,
    ) -> AnyElement {
        let project = p.id;
        let layout = self.thread_layouts.get(&p.target);
        let (title, working, alert, key, open, recent) = match row {
            Row::Section(name) => {
                return div()
                    .h(px(ROW))
                    .px_2()
                    .flex()
                    .items_center()
                    .text_size(px(typography::SMALL))
                    .text_color(c.muted)
                    .font_weight(FontWeight::MEDIUM)
                    .when(index != 0, |d| d.border_t_1().border_color(c.border))
                    .child(name)
                    .into_any_element();
            }
            Row::Open(id) => {
                let Some(tab) = self.tabs.iter().find(|t| t.id == id) else {
                    return div().h(px(ROW)).into_any_element();
                };
                (
                    tab.title(),
                    tab.frame.as_ref().is_some_and(|f| f.working),
                    tab.alert(),
                    ThreadKey::for_tab(tab),
                    Some(tab),
                    None,
                )
            }
            Row::Recent(_) | Row::Saved(_) => {
                let t = match row {
                    Row::Recent(i) => p.history[i].clone(),
                    Row::Saved(i) => layout.bookmarks[i].thread(),
                    _ => unreachable!(),
                };
                (
                    t.title.clone(),
                    t.working,
                    t.attention.map(Alert::Request),
                    Some(ThreadKey::new(&t.backend, &t.id)),
                    None,
                    Some(t),
                )
            }
        };
        let title = if title.trim().is_empty() {
            "Untitled thread".into()
        } else {
            title
        };
        let active = open.is_some_and(|tab| tab.id == self.active);
        let draft = open
            .and_then(|t| t.saved.as_ref())
            .is_some_and(|s| !s.draft.is_empty() || !s.images.is_empty());
        let ink = if active { c.selected_ink } else { c.ink };
        let tip = match alert {
            Some(a) => format!("{title} · {}", a.label()),
            None => title.clone(),
        };
        let mut item = div()
            .id(("thread", index))
            .group("thread")
            .role(Role::Button)
            .aria_label(title.clone())
            .when_some(alert, |d, a| d.aria_description(a.label()))
            .aria_selected(active)
            .h(px(ROW))
            .w_full()
            .px(px(7.))
            .gap(px(4.))
            .flex()
            .items_center()
            .text_size(px(typography::UI))
            .cursor_pointer()
            .rounded(px(8.))
            .text_color(ink)
            .when(active, |d| {
                d.bg(c.selected).font_weight(FontWeight::SEMIBOLD)
            })
            .when(!active, |d| d.hover(|d| d.bg(c.selected.opacity(0.55))))
            .when(
                self.compact_threads() && self.sidebar_cursor == Some(index),
                |d| d.aria_active_descendant().border_1().border_color(ink),
            )
            .when(working && !matches!(alert, Some(Alert::Request(_))), |d| {
                d.child(div().flex_none().size(px(6.)).rounded_full().bg(ink))
            })
            .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone(), c)).into())
            .child(div().flex_1().min_w_0().truncate().child(title.clone()));
        if let Some(key) = key {
            let saved = layout.bookmarked(&key);
            let (icon, label) = if saved {
                (Icon::Bookmarked, "Remove thread bookmark")
            } else {
                (Icon::Bookmark, "Bookmark thread")
            };
            let hint = if active {
                format!("{label} ({}D)", crate::input::shortcut("⌘⇧", "Ctrl+Shift+"))
            } else {
                label.into()
            };
            item = drag::draggable(item, project, &key, title.clone(), c, cx);
            let bookmark = Bookmark { key, title };
            item = item.child(
                button(
                    ("bookmark-thread", index),
                    icon,
                    label,
                    hint,
                    ChromeColors { ink, ..c },
                )
                .size(px(21.))
                .when(active, |d| {
                    d.aria_keyshortcuts(crate::input::shortcut("Meta+Shift+D", "Control+Shift+D"))
                })
                .when(!saved && (!active || alert.is_some()), |d| {
                    d.hidden().group_hover("thread", |d| d.flex())
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.toggle_thread_bookmark(project, bookmark.clone(), cx);
                })),
            );
        }
        let item = if let Some(tab) = open {
            let id = tab.id;
            item.when(draft && !active && alert.is_none(), |d| {
                d.child(secondary("Draft".into(), c))
            })
            .child(
                button(
                    ("close-thread", id),
                    Icon::Close,
                    "Close thread",
                    if active {
                        crate::input::shortcut("Close thread (⌘W)", "Close thread (Ctrl+W)")
                    } else {
                        "Close thread"
                    },
                    ChromeColors { ink, ..c },
                )
                .size(px(21.))
                .when(!active || alert.is_some(), |d| {
                    d.hidden().group_hover("thread", |d| d.flex())
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.remove(id);
                    w.focus(&app.focus, cx);
                    cx.notify();
                })),
            )
            .on_click(cx.listener(move |app, _, w, cx| app.open_thread_row(id, w, cx)))
        } else if let Some(thread) = recent {
            item.when(thread.updated_at > 0 && alert.is_none(), |d| {
                d.child(secondary(elapsed(thread.updated_at), c))
            })
            .on_click(
                cx.listener(move |app, _, w, cx| app.open_history_thread(project, &thread, w, cx)),
            )
        } else {
            item
        };
        item.when_some(alert, |d, alert| {
            d.child(alert.badge(if active { c.selected } else { c.panel }))
        })
        .into_any_element()
    }
}

fn secondary(text: String, c: ChromeColors) -> Div {
    div()
        .text_size(px(typography::SMALL))
        .text_color(c.muted)
        .group_hover("thread", |d| d.hidden())
        .child(text)
}
