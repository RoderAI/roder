//! A project landing view for a fresh conversation. Keep the composer mounted
//! and use the same project history and resume path as the thread sidebar.
use super::{Workspace, alerts::Alert, projects::Project, sidebar};
use crate::conversation::label;
use crate::icons::{Icon, Tip};
use crate::session::Target;
use crate::theme::{ChromeColors, readable_ink};
use crate::typography;
use gpui::{prelude::*, *};
use roder_tui::{NativeInput, NativeTabLocation, NativeThread, NativeViewState};

const RECENT_LIMIT: usize = 5;

fn recent<'a>(
    history: &'a [NativeThread],
    backend: &str,
    current: &str,
) -> impl Iterator<Item = &'a NativeThread> {
    // The daemon supplies most recently updated first, independent of the
    // sidebar's bookmarks and custom sort order.
    history
        .iter()
        .filter(move |t| t.backend == backend && t.id != current)
        .take(RECENT_LIMIT)
}

fn project_header(
    p: &Project,
    branch: Option<&String>,
    frame: &NativeViewState,
    c: ChromeColors,
    cx: &Context<Workspace>,
) -> Div {
    let icon = match p.target {
        Target::Local(_) => Icon::Folder.draw(readable_ink(c.panel, rgb(0xefbe83), rgb(0x88501d))),
        Target::Ssh(_) => Icon::Terminal.draw(readable_ink(c.panel, rgb(0x99e5a2), rgb(0x166c37))),
    };
    let detail = match &frame.remote_workspace {
        Some(path) => {
            let provider = match &p.target {
                Target::Ssh(host) if host.starts_with("computesdk://") => "ComputeSDK",
                Target::Ssh(host) if host.starts_with("boat://") => "Boat",
                _ => "SSH",
            };
            format!("{provider} · {path}")
        }
        None => p.detail(),
    };
    let tip = detail.clone();
    div()
        .flex()
        .items_center()
        .gap(px(13.))
        .px_2()
        .mb(px(26.))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(px(44.))
                .rounded(px(12.))
                .bg(c.panel)
                .border_1()
                .border_color(c.border)
                .child(icon.size(px(23.))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    label("welcome-project", p.label())
                        .truncate()
                        .text_size(px(20.))
                        .line_height(px(25.))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(typography::UI))
                        .text_color(c.muted)
                        .child(
                            label("welcome-path", detail)
                                .min_w_0()
                                .truncate()
                                .text_ellipsis_start()
                                .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone(), c)).into()),
                        )
                        .when_some(branch, |d, branch| {
                            d.child(div().w(px(1.)).h(px(12.)).bg(c.border)).child(
                                div()
                                    .id("welcome-branch")
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .min_w_0()
                                    .child(Icon::Branch.draw(c.muted).size(px(14.)))
                                    .child(div().min_w_0().truncate().child(branch.clone()))
                                    .when(matches!(p.target, Target::Local(_)), |d| {
                                        d.role(Role::Button)
                                            .aria_label(format!("Switch Branch · {branch}"))
                                            .cursor_pointer()
                                            .rounded_md()
                                            .hover(move |d| d.bg(c.ink.opacity(0.08)))
                                            .child(Icon::Chevron.draw(c.muted).size(px(11.)))
                                            .on_click(
                                                cx.listener(|app, _, w, cx| app.pick_branch(w, cx)),
                                            )
                                    }),
                            )
                        }),
                ),
        )
}

impl Workspace {
    pub(crate) fn shows_welcome(frame: &NativeViewState) -> bool {
        frame.messages.is_empty()
            && !frame.working
            && !frame.older_history
            && frame.location == NativeTabLocation::Thread
            && frame.thread_id == frame.session_thread_id
    }

    fn recent_row(
        &self,
        project: usize,
        thread: &NativeThread,
        c: ChromeColors,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (working, alert) = self
            .attached_thread(project, thread)
            .and_then(|tab| Some((tab.frame.as_ref()?.working, tab.alert())))
            .unwrap_or_else(|| (thread.working, thread.attention.map(Alert::Request)));
        let thread = thread.clone();
        let title = thread.title.clone();
        let key = sidebar::ThreadKey::new(&thread.backend, &thread.id);
        let color = self.thread_color(project, &key);
        let bookmark = sidebar::Bookmark {
            key,
            title: title.clone(),
        };
        let anchor = std::rc::Rc::new(std::cell::Cell::new(Point::default()));
        let position = anchor.clone();
        let text = div()
            .min_w_0()
            .flex_1()
            .truncate()
            .on_children_prepainted(move |children, _, _| {
                if let Some(bounds) = children.first() {
                    position.set(bounds.bottom_left());
                }
            })
            .child(title.clone());
        let id = SharedString::from(format!("resume-{}-{}", thread.backend, thread.id));
        self.transcript_button(id, format!("Resume {title}"), c)
            .h(px(40.))
            .gap(px(11.))
            .child(Icon::Conversation.draw(c.muted))
            .map(|d| {
                let work = self
                    .projects
                    .iter()
                    .find(|p| p.id == project)
                    .map_or(&[][..], |p| self.labels.work(&p.target, &bookmark.key));
                let git = self.git.get(project, thread.checkout.as_deref());
                sidebar::thread_details(d, &title, alert, color, (work, git), c.panel, c)
            })
            .map(|d| sidebar::with_thread_menu(d, project, bookmark.clone(), cx))
            .on_key_down(cx.listener(move |app, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "f10" && e.keystroke.modifiers.shift {
                    w.prevent_default();
                    cx.stop_propagation();
                    app.open_thread_menu(project, bookmark.clone(), anchor.get(), cx);
                }
            }))
            .child(text)
            .when_some(alert, |d, alert| d.child(alert.badge(c.panel)))
            .when(alert.is_none(), |d| {
                let status = if working {
                    "Running".to_string()
                } else if thread.updated_at > 0 {
                    sidebar::elapsed(thread.updated_at)
                } else {
                    return d;
                };
                d.child(
                    div()
                        .flex_none()
                        .text_size(px(typography::UI))
                        .text_color(c.muted)
                        .child(status),
                )
            })
            .on_click(cx.listener(move |app, _, window, cx| {
                app.open_history_thread(project, &thread, window, cx);
            }))
    }

    pub(crate) fn welcome(
        &self,
        frame: &NativeViewState,
        c: ChromeColors,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = self.active_project_id();
        let project = self
            .projects
            .iter()
            .find(|p| p.id == id)
            .expect("attached project");
        let rows = recent(&project.history, &frame.backend, &frame.session_thread_id)
            .map(|thread| self.recent_row(id, thread, c, cx))
            .collect::<Vec<_>>();
        let empty = rows.is_empty();
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .mb_1()
            .child(
                label("welcome-recent", "Recent threads".into())
                    .pl_2()
                    .text_color(c.muted)
                    .font_weight(FontWeight::MEDIUM),
            )
            .child(
                self.transcript_button("welcome-browse", "Browse threads".into(), c)
                    .h(px(28.))
                    .text_size(px(typography::UI))
                    .child("View all")
                    .child(Icon::Threads.draw(c.muted).size(px(14.)))
                    .on_click(cx.listener(|app, _, w, cx| {
                        w.focus(&app.focus, cx);
                        app.send(NativeInput::Threads);
                    })),
            );
        let content = div()
            .w_full()
            .max_w(px(560.))
            .mx_auto()
            .py_4()
            .flex_none()
            .flex()
            .flex_col()
            .child(project_header(
                project,
                self.git.branch.as_ref().or(frame.branch.as_ref()),
                frame,
                c,
                cx,
            ))
            .child(header)
            .children(rows)
            .when_some(project.error.clone(), |d, error| {
                d.child(
                    self.transcript_button("welcome-retry", "Retry loading threads".into(), c)
                        .h(px(36.))
                        .tooltip(move |_, cx| cx.new(|_| Tip(error.clone(), c)).into())
                        .child(Icon::Refresh.draw(c.muted))
                        .child("Retry loading threads")
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.refresh_history();
                            cx.notify();
                        })),
                )
            })
            .when(empty && project.error.is_none(), |d| {
                d.child(
                    div()
                        .px_2()
                        .py_2()
                        .text_color(c.muted)
                        .child(if project.loading {
                            "Loading threads…"
                        } else {
                            "No recent threads in this project."
                        }),
                )
            });
        div()
            .id(("project-welcome", id))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(24.))
            .flex()
            .flex_col()
            .text_size(px(typography::PRIMARY))
            .child(div().flex_1())
            .child(content)
            .child(div().flex_1())
    }
}

#[cfg(test)]
mod tests {
    use super::{NativeThread, recent};

    #[test]
    fn recent_keeps_server_order_and_filters_before_limiting_rows() {
        let history =
            ["current", "different", "z", "a", "d", "b", "c", "old"].map(|id| NativeThread {
                checkout: None,
                coordinator: false,
                id: id.into(),
                title: "Shared title".into(),
                backend: if id == "different" { "pi" } else { "roder" }.into(),
                updated_at: 0,
                working: false,
                attention: None,
                automations: vec![],
            });
        let ids = recent(&history, "roder", "current")
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(ids, ["z", "a", "d", "b", "c"]);
        assert_eq!(recent(&[], "roder", "current").count(), 0);
    }
}
