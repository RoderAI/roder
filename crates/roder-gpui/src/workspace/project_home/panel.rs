use super::*;

fn action(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    c: ChromeColors,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .cursor_pointer()
        .text_color(c.ink)
        .hover(|d| d.bg(c.selected).text_color(c.selected_ink))
        .rounded_md()
        .px_1()
        .py_1()
        .child(label)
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
        let tab_id = tab.id;
        let mut panel = div()
            .id(("project-board", id))
            .overflow_y_scroll()
            .flex_none()
            .border_1()
            .border_color(c.border)
            .bg(c.panel)
            .p_3()
            .text_size(px(typography::UI))
            .text_color(c.ink)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(typography::TITLE))
                            .child("Project"),
                    )
                    .child(
                        action("refresh-project", "Refresh", c).on_click(cx.listener(
                            move |app, _, _, cx| {
                                app.refresh_history();
                                app.load_board(id, cx);
                            },
                        )),
                    ),
            )
            .when_some(tab.frame.as_ref(), |d, f| {
                d.child(
                    action("project-model", format!("Model · {}", f.model_label), c)
                        .truncate()
                        .on_click(cx.listener(move |app, _, _, _| {
                            app.send_to(tab_id, NativeInput::Models)
                        })),
                )
                .child(
                    action(
                        "project-effort",
                        format!(
                            "Reasoning · {}",
                            if f.reasoning.is_empty() {
                                "Auto"
                            } else {
                                &f.reasoning
                            }
                        ),
                        c,
                    )
                    .on_click(
                        cx.listener(move |app, _, _, _| app.send_to(tab_id, NativeInput::Effort)),
                    ),
                )
            });
        let board = match &p.home.board {
            Some(Ok(board)) => board,
            Some(Err(e)) => return panel.child(e.clone()),
            None => return panel.child("Loading canvas…"),
        };
        let revision = board.canvas.revision;
        let mut levels = div().flex().gap_1().flex_wrap();
        for (label, limit) in [("Pause", 0), ("6/day", 6), ("24/day", 24), ("96/day", 96)] {
            levels = levels.child(
                action(label, label, c)
                    .when(board.review_limit == limit, |d| {
                        d.bg(c.selected).text_color(c.selected_ink)
                    })
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.update_board(
                            id,
                            move |root| Store::open(root)?.set_review_limit(limit),
                            w,
                            cx,
                        );
                    })),
            );
        }
        let state = if board.review_limit == 0 {
            "Paused".into()
        } else {
            format!(
                "{} left today",
                board.review_limit.saturating_sub(board.reviews_used)
            )
        };
        let mut modes = div().flex().flex_wrap().gap_1();
        for (label, persistent) in [("Persistent", true), ("Workers only", false)] {
            modes = modes.child(
                action(label, label, c)
                    .when(board.persistent == persistent, |d| {
                        d.bg(c.selected).text_color(c.selected_ink)
                    })
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.update_board(
                            id,
                            move |root| Store::open(root)?.set_persistent(persistent),
                            w,
                            cx,
                        );
                    })),
            );
        }
        let explanation = if board.persistent {
            format!(
                "Follows {} active issues and contacted workers.",
                board.checkpoints.len()
            )
        } else {
            "Checks contacted workers for completion or blockers.".into()
        };
        panel = panel
            .child(
                div()
                    .mt_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("Auto reviews · {state}")),
            )
            .child(modes)
            .child(levels)
            .child(div().text_color(c.muted).px_1().pb_2().child(format!(
                "{explanation} Uses model credits. Resets at 00:00 UTC."
            )));
        let mut linked = std::collections::HashSet::new();
        for (index, b) in board.canvas.blocks.iter().enumerate() {
            let edit = Edit::Block(revision, b.clone());
            let card = div()
                .mt_2()
                .rounded_lg()
                .border_1()
                .border_color(c.border)
                .p_2()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(b.title.clone()),
                );
            let body = match &b.content {
                Content::Heading => {
                    panel = panel.child(
                        action(("heading", index), b.title.clone(), c)
                            .mt_3()
                            .font_weight(FontWeight::BOLD)
                            .on_click(cx.listener(move |app, _, w, cx| {
                                app.canvas_edit(id, edit.clone(), w, cx)
                            })),
                    );
                    continue;
                }
                Content::Note { text } => text.clone(),
                Content::Decision { reason } => format!("Decision · {reason}"),
                Content::Metric { value, unit } => format!("{value} {unit}"),
                Content::Thread { thread } => {
                    panel = panel.child(card.child(self.thread_link(
                        p,
                        thread,
                        ("block-thread", index),
                        c,
                        cx,
                    )));
                    continue;
                }
                Content::Issue { issue } => {
                    if let Some(i) = board.issues.iter().find(|i| i.id == *issue)
                        && linked.insert(*issue)
                    {
                        panel = panel.child(card.child(self.issue_card(p, i, c, cx)));
                    }
                    continue;
                }
            };
            panel = panel.child(
                card.child(
                    action(("edit-block", index), body, c)
                        .when(matches!(b.content, Content::Metric { .. }), |d| {
                            d.text_size(px(22.))
                        })
                        .on_click(cx.listener(move |app, _, w, cx| {
                            app.canvas_edit(id, edit.clone(), w, cx)
                        })),
                ),
            );
        }
        let done = board
            .issues
            .iter()
            .filter(|i| i.status == Status::Done)
            .count();
        panel = panel
            .child(
                div()
                    .mt_2()
                    .flex()
                    .gap_2()
                    .child(action("add-note", "+ Note", c).on_click(cx.listener(
                        move |app, _, w, cx| {
                            app.canvas_edit(
                                id,
                                Edit::Block(
                                    revision,
                                    Block {
                                        id: format!("note-{}", revision + 1),
                                        title: "Note".into(),
                                        content: Content::Note {
                                            text: String::new(),
                                        },
                                    },
                                ),
                                w,
                                cx,
                            );
                        },
                    )))
                    .child(action("add-issue", "+ Issue", c).on_click(cx.listener(
                        move |app, _, w, cx| {
                            app.canvas_edit(
                                id,
                                Edit::Issue(Issue {
                                    id: 0,
                                    revision: 0,
                                    title: String::new(),
                                    status: Status::Todo,
                                    detail: String::new(),
                                    thread: None,
                                    updated: 0,
                                }),
                                w,
                                cx,
                            );
                        },
                    ))),
            )
            .child(
                div()
                    .mt_3()
                    .mb_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("Issues · {done}/{} done", board.issues.len())),
            );
        for i in &board.issues {
            if !linked.contains(&i.id) {
                panel = panel.child(self.issue_card(p, i, c, cx));
            }
        }
        panel = panel.child(
            div()
                .mt_3()
                .mb_1()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Managed threads"),
        );
        if board.tracked.is_empty() {
            panel = panel.child(
                div()
                    .text_color(c.muted)
                    .child("Ask the manager to start or follow up on a thread."),
            );
        }
        for (index, thread) in board.tracked.iter().enumerate() {
            panel = panel.child(self.thread_link(p, thread, ("managed", index), c, cx));
        }
        panel
    }

    fn thread_link(
        &self,
        p: &Project,
        thread: &str,
        key: (&'static str, usize),
        c: ChromeColors,
        cx: &Context<Self>,
    ) -> Div {
        let id = p.id;
        let Some(t) = p
            .history
            .iter()
            .find(|t| t.id == thread && t.backend == "roder" && !t.coordinator)
            .cloned()
        else {
            return div()
                .text_color(c.muted)
                .truncate()
                .child(format!("Unavailable · {thread}"));
        };
        let state = if t.attention.is_some() {
            "Needs input"
        } else if t.working {
            "Working"
        } else {
            "Open"
        };
        div().child(
            action(key, format!("{state} › {}", t.title), c)
                .truncate()
                .on_click(cx.listener(move |app, _, w, cx| app.open_history_thread(id, &t, w, cx))),
        )
    }

    fn issue_card(&self, p: &Project, issue: &Issue, c: ChromeColors, cx: &Context<Self>) -> Div {
        let id = p.id;
        let key = issue.id as usize;
        let edit = Edit::Issue(issue.clone());
        let mut card = div()
            .border_t_1()
            .border_color(c.border)
            .py_1()
            .child(
                action(("issue", key), format!("#{}  {}", issue.id, issue.title), c)
                    .font_weight(FontWeight::MEDIUM)
                    .on_click(
                        cx.listener(move |app, _, w, cx| app.canvas_edit(id, edit.clone(), w, cx)),
                    ),
            )
            .when(!issue.detail.is_empty(), |d| {
                d.child(div().text_color(c.muted).px_1().child(issue.detail.clone()))
            });
        let mut bar = div().flex().flex_wrap().gap_1();
        for (name, status) in [
            ("Todo", Status::Todo),
            ("Doing", Status::Doing),
            ("Blocked", Status::Blocked),
            ("Done", Status::Done),
        ] {
            let mut changed = issue.clone();
            changed.status = status;
            bar = bar.child(
                action((name, key), name, c)
                    .text_color(c.muted)
                    .when(status == issue.status, |d| {
                        d.bg(c.selected).text_color(c.selected_ink)
                    })
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.save_edit(id, Edit::Issue(changed.clone()), w, cx)
                    })),
            );
        }
        card = card.child(bar);
        if let Some(thread) = &issue.thread {
            card = card.child(self.thread_link(p, thread, ("assignment", key), c, cx));
        }
        card
    }
}
