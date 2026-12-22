use super::layout::Row;
use super::*;
use crate::workspace::labels::{Label, WorkLabel};

fn description(alert: Option<Alert>, color: Option<Label>) -> Option<String> {
    match (alert, color) {
        (Some(a), Some(color)) => Some(format!("{} · {} label", a.label(), color.name())),
        (None, Some(color)) => Some(format!("{} label", color.name())),
        (Some(a), None) => Some(a.label().to_owned()),
        (None, None) => None,
    }
}

pub(in crate::workspace) fn thread_details(
    row: Stateful<Div>,
    title: &str,
    alert: Option<Alert>,
    color: Option<Label>,
    (manual, git): (&[WorkLabel], Option<&git_status::Status>),
    background: Rgba,
    c: ChromeColors,
) -> Stateful<Div> {
    let work = WorkLabel::ALL.into_iter().filter(|tag| {
        manual.contains(tag) || git.is_some_and(|status| status.labels.contains(tag))
    });
    let mut description = work.clone().fold(description(alert, color), |detail, tag| {
        Some(match detail {
            Some(text) => format!("{text} · {}", tag.name()),
            None => tag.name().to_owned(),
        })
    });
    if let Some(status) = git {
        let detail = description.get_or_insert_default();
        if !detail.is_empty() {
            detail.push('\n');
        }
        detail.push_str(&status.detail);
    }
    if !manual.is_empty() {
        let names = manual
            .iter()
            .map(|tag| tag.name())
            .collect::<Vec<_>>()
            .join(", ");
        description
            .get_or_insert_default()
            .push_str(&format!("\nManual: {names}"));
    }
    let tip = match &description {
        Some(detail) => format!("{title} · {detail}"),
        None => title.to_owned(),
    };
    row.when_some(description, |d, detail| d.aria_description(detail))
        .when_some(color, |d, label| d.child(label.marker(background)))
        .children(work.map(|tag| tag.badge(background)))
        .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone(), c)).into())
}

pub(in crate::workspace) fn with_thread_menu(
    row: Stateful<Div>,
    project: usize,
    bookmark: Bookmark,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    row.aria_keyshortcuts("Shift+F10").on_mouse_down(
        MouseButton::Right,
        cx.listener(move |app, e: &MouseDownEvent, w, cx| {
            w.prevent_default();
            cx.stop_propagation();
            app.open_thread_menu(
                project,
                bookmark.clone(),
                e.position + point(px(0.), px(17.)),
                cx,
            );
        }),
    )
}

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
            cx.processor(move |app, range: std::ops::Range<usize>, window, cx| {
                let Some(p) = app.projects.iter().find(|p| p.id == id) else {
                    return Vec::new();
                };
                let focused = app.sidebar_focus.is_focused(window);
                range
                    .map(|i| app.thread_row(p, i, rows[i], focused, c, cx))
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
        focused: bool,
        c: ChromeColors,
        cx: &Context<Self>,
    ) -> AnyElement {
        let project = p.id;
        let layout = self.thread_layouts.get(&p.target);
        let (title, working, alert, key, open, recent) = match row {
            Row::Section(name) => {
                return div()
                    .h(px(ROW))
                    .w_full()
                    .px(px(7.))
                    .when(index != 0, |d| d.pt(px(6.)))
                    .flex()
                    .items_center()
                    .text_size(px(typography::SMALL))
                    .text_color(c.muted)
                    .font_weight(FontWeight::MEDIUM)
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
        let grouped = p.is_split() && open.is_some_and(|tab| p.panes.contains(tab.id));
        let draft = open
            .and_then(|t| t.saved.as_ref())
            .is_some_and(|s| !s.draft.is_empty() || !s.images.is_empty());
        let ink = if active { c.selected_ink } else { c.ink };
        let background = if active { c.selected } else { c.panel };
        let color = key.as_ref().and_then(|key| self.thread_color(project, key));
        let checkout = open
            .and_then(|t| t.frame.as_ref()?.checkout.as_deref())
            .or_else(|| recent.as_ref()?.checkout.as_deref());
        let git = self.git.get(project, checkout);
        let shortcut = key
            .as_ref()
            .and_then(|key| layout.bookmarks.iter().take(9).position(|b| b.key == *key))
            .map(|i| i + 1);
        let work = key
            .as_ref()
            .map_or(&[][..], |key| self.labels.work(&p.target, key));
        let automations = key.as_ref().map_or(&[][..], |key| self.automations(p, key));
        let paused = !automations.is_empty() && automations.iter().all(|a| a.paused);
        // Group hover styles are applied after layout. Decide which controls
        // need space before measuring the title, including during a drag.
        let row_id = (project, index);
        let hovered = self.sidebar_hover == Some(row_id);
        let show_actions = hovered || (active && alert.is_none());
        let mut item = div()
            .id(("thread", index))
            .on_hover(cx.listener(move |app, inside: &bool, _, cx| {
                if *inside {
                    app.sidebar_hover = Some(row_id);
                } else if app.sidebar_hover == Some(row_id) {
                    app.sidebar_hover = None;
                } else {
                    return;
                }
                cx.notify();
            }))
            .role(Role::Button)
            .aria_label(if grouped {
                format!("Pane {index}: {title}")
            } else {
                title.clone()
            })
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
            .when(grouped, |d| {
                d.rounded(px(3.))
                    .bg(c.selected.opacity(0.32))
                    .child(
                        div()
                            .flex_none()
                            .h_full()
                            .w(px(2.))
                            .bg(c.muted.opacity(0.55)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(14.))
                            .text_size(px(typography::SMALL))
                            .child(index.to_string()),
                    )
            })
            .text_color(ink)
            .when(active, |d| {
                d.bg(c.selected).font_weight(FontWeight::SEMIBOLD)
            })
            .when(!active, |d| d.hover(|d| d.bg(c.selected.opacity(0.55))))
            .when(
                focused && self.sidebar_cursor.map_or(active, |i| i == index),
                |d| d.aria_active_descendant().border_1().border_color(ink),
            )
            .map(|d| {
                let mut tip = shortcut
                    .map(|n| format!("{title} · {}{n}", crate::input::shortcut("⌥⌘", "Ctrl+Alt+")));
                for automation in automations {
                    let state = if automation.paused { " (paused)" } else { "" };
                    tip.get_or_insert_with(|| title.clone()).push_str(&format!(
                        "\n{}: {}{state}",
                        automation.name, automation.cadence
                    ));
                }
                thread_details(
                    d,
                    tip.as_deref().unwrap_or(&title),
                    alert,
                    color,
                    (work, git),
                    background,
                    c,
                )
            })
            .when(open.is_some_and(Tab::is_terminal), |d| {
                d.child(Icon::Terminal.draw(ink).size(px(14.)))
            })
            .when(!automations.is_empty(), |d| {
                let ink = if paused { c.muted } else { ink };
                d.child(Icon::Clock.draw(ink).size(px(14.)))
            })
            .child(div().flex_1().min_w_0().truncate().child(title.clone()))
            .when(paused && !hovered && alert.is_none(), |d| {
                d.child(secondary("Paused".into(), c))
            })
            .when(working && !matches!(alert, Some(Alert::Request(_))), |d| {
                d.child(crate::workspace::activity::Activity(ink))
            });
        let source = (open.map(|tab| tab.id), key.as_ref());
        item = drag::draggable(item, project, source, title.clone(), color, c, cx);
        if let Some(key) = key {
            let saved = layout.bookmarked(&key);
            let (icon, label) = if saved {
                (Icon::Bookmarked, "Remove thread bookmark")
            } else {
                (Icon::Bookmark, "Bookmark thread")
            };
            let hint = if active {
                format!("{label} ({})", crate::input::shortcut("⌥⌘B", "Ctrl+Alt+B"))
            } else {
                label.into()
            };
            let bookmark = Bookmark { key, title };
            let menu_item = bookmark.clone();
            item = with_thread_menu(item, project, bookmark.clone(), cx)
                .when_some(shortcut, |d, n| {
                    d.aria_keyshortcuts(format!(
                        "Shift+F10 {}{n}",
                        crate::input::shortcut("Meta+Alt+", "Control+Alt+")
                    ))
                })
                .child(
                    button(
                        ("thread-actions", index),
                        Icon::More,
                        "More thread actions",
                        "Thread actions (⇧F10)",
                        ChromeColors { ink, ..c },
                    )
                    .size(px(21.))
                    .when(!show_actions, |d| d.hidden())
                    .on_mouse_down(MouseButton::Left, |_, w, cx| {
                        w.prevent_default();
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(
                        move |app, event: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            let anchor = event.position() + point(px(12.), -px(12.));
                            app.open_thread_menu(project, menu_item.clone(), anchor, cx);
                        },
                    )),
                )
                .child(
                    button(
                        ("bookmark-thread", index),
                        icon,
                        label,
                        hint,
                        ChromeColors { ink, ..c },
                    )
                    .size(px(21.))
                    .when(active, |d| {
                        d.aria_keyshortcuts(crate::input::shortcut("Meta+Alt+B", "Control+Alt+B"))
                    })
                    .when(!saved && !show_actions, |d| d.hidden())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.toggle_thread_bookmark(project, bookmark.clone(), cx);
                    })),
                );
        }
        let item = if let Some(tab) = open {
            let id = tab.id;
            item.when(
                draft && !paused && !active && !hovered && alert.is_none(),
                |d| d.child(secondary("Draft".into(), c)),
            )
            .child(
                button(
                    ("close-thread", id),
                    Icon::Close,
                    if tab.is_terminal() {
                        "Close terminal"
                    } else {
                        "Close thread"
                    },
                    if tab.is_terminal() {
                        "End terminal session"
                    } else if active {
                        crate::input::shortcut("Close thread (⌘W)", "Close thread (Ctrl+W)")
                    } else {
                        "Close thread"
                    },
                    ChromeColors { ink, ..c },
                )
                .size(px(21.))
                .when(!show_actions, |d| d.hidden())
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
            item.when(
                thread.updated_at > 0 && !paused && !hovered && alert.is_none(),
                |d| d.child(secondary(elapsed(thread.updated_at), c)),
            )
            .on_click(
                cx.listener(move |app, _, w, cx| app.open_history_thread(project, &thread, w, cx)),
            )
        } else {
            item
        };
        item.when_some(alert.filter(|_| !hovered), |d, alert| {
            d.child(alert.badge(background))
        })
        .into_any_element()
    }
}

fn secondary(text: String, c: ChromeColors) -> Div {
    div()
        .text_size(px(typography::SMALL))
        .text_color(c.muted)
        .child(text)
}

#[cfg(test)]
mod tests {
    use super::{Alert, Label, description};
    use roder_tui::NativeAttention;

    #[test]
    fn label_descriptions_keep_thread_alerts_and_clear_independently() {
        let approval = Some(Alert::Request(NativeAttention::Approval));
        assert_eq!(
            description(approval, Some(Label::Blue)).as_deref(),
            Some("Needs approval · Blue label")
        );
        assert_eq!(
            description(approval, None).as_deref(),
            Some("Needs approval")
        );
        assert_eq!(
            description(None, Some(Label::Orange)).as_deref(),
            Some("Orange label")
        );
        assert_eq!(description(None, None), None);
    }
}
