use super::*;

pub(super) fn choice(label: &'static str, selected: bool, c: ChromeColors) -> Stateful<Div> {
    control(label, label, c)
        .flex_1()
        .h(px(26.))
        .justify_center()
        .text_size(px(typography::SMALL))
        .text_color(c.muted)
        .when(selected, |d| d.bg(c.ink.opacity(0.11)).text_color(c.ink))
        .child(label)
}

impl Workspace {
    pub(super) fn toggle_project_settings(&mut self, id: usize, cx: &mut Context<Self>) {
        let home = &mut self.project_mut(id).home;
        home.settings = !home.settings;
        home.status_menu = None;
        cx.notify();
    }

    pub(super) fn project_settings(
        &self,
        p: &Project,
        tab: &Tab,
        board: &Board,
        c: ChromeColors,
        cx: &Context<Self>,
    ) -> Div {
        let id = p.id;
        let tab_id = tab.id;
        let mut settings = div().mt_2().p_3().rounded_lg().bg(c.ink.opacity(0.045));
        if let Some(f) = &tab.frame {
            for (name, value, input) in [
                ("Model", f.model_label.clone(), NativeInput::Models),
                ("Reasoning", f.reasoning.clone(), NativeInput::Effort),
            ] {
                let model = matches!(input, NativeInput::Models);
                settings = settings.child(
                    control(name, format!("{name} · {value}"), c)
                        .h(px(30.))
                        .child(div().flex_none().child(name))
                        .child(
                            muted(c)
                                .flex_1()
                                .min_w_0()
                                .text_right()
                                .truncate()
                                .child(value),
                        )
                        .child(Icon::ChevronRight.draw(c.muted).size(px(11.)))
                        .on_click(cx.listener(move |app, _, _, _| {
                            app.send_to(
                                tab_id,
                                if model {
                                    NativeInput::Models
                                } else {
                                    NativeInput::Effort
                                },
                            )
                        })),
                );
            }
        }
        let mut modes = row().gap_1();
        for (label, persistent) in [("Persistent", true), ("Workers only", false)] {
            modes = modes.child(choice(label, board.persistent == persistent, c).on_click(
                cx.listener(move |app, _, w, cx| {
                    app.update_board(
                        id,
                        move |root| Store::open(root)?.set_persistent(persistent),
                        w,
                        cx,
                    );
                }),
            ));
        }
        let mut levels = row().gap_1();
        for (label, limit) in [("Pause", 0), ("6/day", 6), ("24/day", 24), ("96/day", 96)] {
            levels = levels.child(choice(label, board.review_limit == limit, c).on_click(
                cx.listener(move |app, _, w, cx| {
                    app.update_board(
                        id,
                        move |root| Store::open(root)?.set_review_limit(limit),
                        w,
                        cx,
                    );
                }),
            ));
        }
        settings
            .when_some(tab.frame.as_ref(), |d, f| {
                d.child(muted(c).mt_2().child(format!("Permissions · {}", f.mode)))
            })
            .child(muted(c).mt_2().mb_1().child("Automatic reviews"))
            .child(modes)
            .child(muted(c).mt_3().mb_1().child("Daily limit"))
            .child(levels)
            .child(
                muted(c)
                    .mt_2()
                    .child("Uses model credits. Resets at 00:00 UTC."),
            )
    }
}
