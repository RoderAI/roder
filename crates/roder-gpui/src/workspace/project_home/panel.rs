use super::*;
mod settings;
use crate::{icons::button, theme::readable_ink};

fn row() -> Div {
    div().flex().items_center().gap_2().min_w_0()
}

fn control(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    c: ChromeColors,
) -> Stateful<Div> {
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(label.into())
        .cursor_pointer()
        .rounded_md()
        .hover(move |d| d.bg(c.ink.opacity(0.06)))
}

fn muted(c: ChromeColors) -> Div {
    div().text_size(px(typography::SMALL)).text_color(c.muted)
}

fn dot(color: Rgba) -> Div {
    div().size(px(7.)).flex_none().rounded_full().bg(color)
}

fn mint(c: ChromeColors) -> Rgba {
    readable_ink(c.panel, rgb(0x75d5af), rgb(0x107453))
}

fn section(title: &'static str, count: String, c: ChromeColors) -> Div {
    row()
        .mt_4()
        .pt_3()
        .pb_2()
        .border_t_1()
        .border_color(c.border)
        .child(
            div()
                .flex_1()
                .text_size(px(typography::PRIMARY))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(muted(c).child(count))
}

impl Workspace {
    pub(in crate::workspace) fn project_panel(
        &self,
        p: &Project,
        tab: &Tab,
        c: ChromeColors,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = p.id;
        let mut panel = div()
            .id(("project-board", id))
            .overflow_y_scroll()
            .flex_none()
            .bg(c.panel)
            .border_l_1()
            .border_color(c.border)
            .px_4()
            .py_3()
            .text_size(px(typography::UI))
            .text_color(c.ink);
        let header = row()
            .h(px(32.))
            .child(
                div()
                    .flex_1()
                    .text_size(px(typography::TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Project"),
            )
            .child(
                button(
                    "project-refresh",
                    Icon::Refresh,
                    "Refresh project",
                    "Refresh project",
                    c,
                )
                .size(px(24.))
                .opacity(0.72)
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.refresh_history();
                    app.load_board(id, cx);
                })),
            )
            .child(
                button(
                    "project-settings",
                    Icon::Sliders,
                    "Project settings",
                    "Model and automatic reviews",
                    c,
                )
                .size(px(26.))
                .when(p.home.settings, |d| d.bg(c.selected))
                .on_click(cx.listener(move |app, _, _, cx| app.toggle_project_settings(id, cx))),
            );
        panel = panel.child(header);
        let board = match &p.home.board {
            Some(Ok(b)) => b,
            Some(Err(e)) => return panel.child(e.clone()),
            None => return panel.child("Loading canvas…"),
        };
        let remaining = board.review_limit.saturating_sub(board.reviews_used);
        let mode = match (board.review_limit, board.persistent) {
            (0, _) => "Paused",
            (_, true) => "Persistent",
            _ => "Workers only",
        };
        let budget = match (board.review_limit, remaining) {
            (0, _) => "Reviews off".into(),
            (_, 0) => "Daily limit reached".into(),
            (_, 1) => "1 review left".into(),
            _ => format!("{remaining} reviews left"),
        };
        panel = panel.child(
            control("project-mode", format!("{mode}, {budget}"), c)
                .h(px(28.))
                .child(dot(if remaining > 0 { mint(c) } else { c.muted }))
                .child(mode)
                .child(muted(c).child(format!("·  {budget}")))
                .child(
                    if p.home.settings {
                        Icon::Up
                    } else {
                        Icon::Chevron
                    }
                    .draw(c.muted)
                    .size(px(11.)),
                )
                .on_click(cx.listener(move |app, _, _, cx| app.toggle_project_settings(id, cx))),
        );
        if p.home.settings {
            panel = panel.child(self.project_settings(p, tab, board, c, cx));
        }

        let mut linked = std::collections::HashSet::new();
        let mut threads = board.tracked.clone();
        let mut canvas = div().mt_3().pt_4().border_t_1().border_color(c.border);
        for (index, b) in board.canvas.blocks.iter().enumerate() {
            let edit = Edit::Block(board.canvas.revision, b.clone());
            let body = match &b.content {
                Content::Issue { issue } => {
                    if let Some(i) = board.issues.iter().find(|i| i.id == *issue)
                        && linked.insert(*issue)
                    {
                        canvas = canvas.child(self.issue_card(p, i, c, cx));
                    }
                    continue;
                }
                Content::Thread { thread } => {
                    if !threads.contains(thread) {
                        threads.push(thread.clone());
                    }
                    continue;
                }
                Content::Heading => div()
                    .w_full()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(b.title.clone()),
                Content::Note { text } if b.id == "brief" => div()
                    .w_full()
                    .child(
                        div()
                            .text_size(px(19.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(b.title.clone()),
                    )
                    .child(
                        div()
                            .mt_2()
                            .text_size(px(typography::BODY))
                            .line_height(px(20.))
                            .text_color(c.muted)
                            .child(text.clone()),
                    ),
                content => {
                    let (text, size) = match content {
                        Content::Metric { value, unit } => (format!("{value} {unit}"), 22.),
                        Content::Decision { reason } => (reason.clone(), typography::PRIMARY),
                        _ => (edit.text().to_owned(), typography::PRIMARY),
                    };
                    div()
                        .w_full()
                        .bg(c.ink.opacity(0.05))
                        .rounded_lg()
                        .p_3()
                        .child(muted(c).child(b.title.clone()))
                        .child(div().mt_1().text_size(px(size)).child(text))
                }
            };
            canvas = canvas.child(
                control(("block", index), format!("Edit {}", b.title), c)
                    .w_full()
                    .mb_2()
                    .child(body)
                    .on_click(
                        cx.listener(move |app, _, w, cx| app.canvas_edit(id, edit.clone(), w, cx)),
                    ),
            );
        }
        let mut next = board.canvas.revision;
        while board
            .canvas
            .blocks
            .iter()
            .any(|b| b.id == format!("note-{next}"))
        {
            next += 1;
        }
        let revision = board.canvas.revision;
        panel = panel.child(
            canvas.child(
                control("add-note", "Add note", c)
                    .h(px(28.))
                    .text_color(c.muted)
                    .child(Icon::Plus.draw(c.muted).size(px(14.)))
                    .child("Add note")
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.canvas_edit(
                            id,
                            Edit::Block(
                                revision,
                                Block {
                                    id: format!("note-{next}"),
                                    title: "Note".into(),
                                    content: Content::Note {
                                        text: String::new(),
                                    },
                                },
                            ),
                            w,
                            cx,
                        )
                    })),
            ),
        );

        let mut issues: Vec<_> = board
            .issues
            .iter()
            .filter(|i| !linked.contains(&i.id))
            .collect();
        issues.sort_by_key(|i| match i.status {
            Status::Doing => 0,
            Status::Blocked => 1,
            Status::Todo => 2,
            Status::Done => 3,
        });
        let done = issues.iter().filter(|i| i.status == Status::Done).count();
        panel = panel.child(
            section("Issues", format!("{done} of {} done", issues.len()), c).child(
                button("add-issue", Icon::Plus, "Add issue", "Add issue", c)
                    .size(px(22.))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.canvas_edit(
                            id,
                            Edit::Issue(Issue {
                                id: 0,
                                revision: 0,
                                title: String::new(),
                                detail: String::new(),
                                status: Status::Todo,
                                thread: None,
                                updated: 0,
                            }),
                            w,
                            cx,
                        )
                    })),
            ),
        );
        if issues.is_empty() {
            panel = panel.child(muted(c).child("No open issues"));
        } else {
            panel = panel.child(
                div()
                    .w_full()
                    .rounded_full()
                    .h(px(3.))
                    .mb_2()
                    .bg(c.border)
                    .child(
                        div()
                            .rounded_full()
                            .h_full()
                            .bg(mint(c))
                            .w(relative(done as f32 / issues.len() as f32)),
                    ),
            );
        }
        for issue in issues {
            panel = panel.child(self.issue_card(p, issue, c, cx));
        }
        for assigned in board.issues.iter().filter_map(|i| i.thread.as_ref()) {
            if !threads.contains(assigned) {
                threads.push(assigned.clone());
            }
        }
        panel = panel.child(section("Threads", threads.len().to_string(), c));
        if threads.is_empty() {
            panel = panel.child(muted(c).child("Assigned threads will appear here."));
        }
        for (index, thread) in threads.iter().enumerate() {
            let Some(t) = p
                .history
                .iter()
                .find(|t| &t.id == thread && t.backend == "roder" && !t.coordinator)
                .cloned()
            else {
                panel = panel.child(muted(c).truncate().child(format!("Unavailable · {thread}")));
                continue;
            };
            let (state, color) = if t.attention.is_some() {
                ("Needs input", status_color(Status::Blocked, c))
            } else if t.working {
                ("Active", mint(c))
            } else {
                ("Idle", c.muted)
            };
            let title = t
                .title
                .split(" From the project coordinator.")
                .next()
                .unwrap_or(&t.title)
                .to_owned();
            panel = panel.child(
                control(("worker", index), format!("Open {title}"), c)
                    .h(px(35.))
                    .child(dot(color))
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .child(muted(c).child(state))
                    .child(Icon::ChevronRight.draw(c.muted).size(px(12.)))
                    .on_click(
                        cx.listener(move |app, _, w, cx| app.open_history_thread(id, &t, w, cx)),
                    ),
            );
        }
        panel
    }

    fn issue_card(&self, p: &Project, issue: &Issue, c: ChromeColors, cx: &Context<Self>) -> Div {
        let id = p.id;
        let issue_id = issue.id;
        let key = issue.id as usize;
        let edit = Edit::Issue(issue.clone());
        let color = status_color(issue.status, c);
        let open = p.home.status_menu == Some(issue.id);
        let marker = div()
            .size(px(14.))
            .flex_none()
            .rounded_full()
            .border_1()
            .border_color(color)
            .flex()
            .items_center()
            .justify_center()
            .when(issue.status == Status::Doing, |d| d.child(dot(color)))
            .when(issue.status == Status::Done, |d| {
                d.child(Icon::Check.draw(color).size(px(11.)))
            })
            .when(issue.status == Status::Blocked, |d| {
                d.child(div().w(px(7.)).h(px(2.)).bg(color))
            });
        let toggle =
            move |app: &mut Workspace, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                app.project_mut(id).home.status_menu = (!open).then_some(issue_id);
                cx.notify();
            };
        let mut card = div()
            .mb_1()
            .rounded_lg()
            .when(issue.status == Status::Doing, |d| {
                d.bg(color.opacity(0.065))
            })
            .child(
                row()
                    .items_start()
                    .gap_1()
                    .min_h(px(36.))
                    .child(
                        control(
                            ("marker", key),
                            format!("Change status of {}", issue.title),
                            c,
                        )
                        .size(px(26.))
                        .mt(px(5.))
                        .flex_none()
                        .justify_center()
                        .child(marker)
                        .on_click(cx.listener(toggle)),
                    )
                    .child(
                        control(("issue", key), format!("Edit issue {}", issue.title), c)
                            .flex_1()
                            .min_w_0()
                            .py_2()
                            .text_size(px(typography::PRIMARY))
                            .line_height(px(20.))
                            .when(issue.status == Status::Done, |d| d.text_color(c.muted))
                            // Bare text in a flex row keeps its full width, so give it a box that can shrink.
                            .child(div().flex_1().min_w_0().child(issue.title.clone()))
                            .on_click(cx.listener(move |app, _, w, cx| {
                                app.canvas_edit(id, edit.clone(), w, cx)
                            })),
                    )
                    .child(
                        control(("status", key), format!("Issue {key} status"), c)
                            .flex_none()
                            .mt(px(5.))
                            .px_1()
                            .gap_1()
                            .h(px(26.))
                            .text_color(color)
                            .text_size(px(typography::SMALL))
                            .child(status_name(issue.status))
                            .child(Icon::Chevron.draw(color).size(px(10.)))
                            .on_click(cx.listener(toggle)),
                    ),
            );
        if open || issue.status == Status::Doing {
            if !issue.detail.is_empty() {
                card = card.child(
                    muted(c)
                        .pl(px(30.))
                        .pr_2()
                        .pb_2()
                        .child(issue.detail.clone()),
                );
            }
            if let Some(thread) = issue
                .thread
                .as_ref()
                .and_then(|thread| {
                    p.history
                        .iter()
                        .find(|t| &t.id == thread && t.backend == "roder" && !t.coordinator)
                })
                .cloned()
            {
                card = card.child(
                    control(("linked", key), "Open assigned thread", c)
                        .ml(px(30.))
                        .mb_2()
                        .gap_1()
                        .child(Icon::Conversation.draw(c.muted).size(px(13.)))
                        .child(muted(c).child("Open thread"))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            app.open_history_thread(id, &thread, w, cx)
                        })),
                );
            }
        }
        if open {
            let mut choices = row().gap_1().p_1();
            for status in [Status::Todo, Status::Doing, Status::Blocked, Status::Done] {
                let mut changed = issue.clone();
                changed.status = status;
                choices = choices.child(
                    choice(status_name(status), status == issue.status, c).on_click(cx.listener(
                        move |app, _, w, cx| {
                            app.project_mut(id).home.status_menu = None;
                            app.save_edit(id, Edit::Issue(changed.clone()), w, cx);
                            cx.notify();
                        },
                    )),
                );
            }
            card = card.child(choices);
        }
        card
    }
}

use settings::choice;

fn status_name(status: Status) -> &'static str {
    match status {
        Status::Todo => "Todo",
        Status::Doing => "Doing",
        Status::Blocked => "Blocked",
        Status::Done => "Done",
    }
}

fn status_color(status: Status, c: ChromeColors) -> Rgba {
    match status {
        Status::Todo => c.muted,
        Status::Doing => readable_ink(c.panel, rgb(0xf3b96e), rgb(0x965008)),
        Status::Blocked => readable_ink(c.panel, rgb(0xf78d86), rgb(0xaa302f)),
        Status::Done => mint(c),
    }
}
