use super::*;
use crate::{composer, conversation::objectives::goal_label, theme::ChromeColors, typography};
use roder_tui::{MAX_THREAD_GOAL_OBJECTIVE_CHARS, NativeGoal, NativeGoalAction, NativeGoalStatus};

pub(super) struct Dialog {
    tab: usize,
    original: NativeGoal,
    confirming: bool,
    scroll: composer::DraftScroll,
    layout: std::cell::RefCell<Option<TextLayout>>,
    focus: Option<Action>,
    anchor: Option<usize>,
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Save,
    Cancel,
    Toggle,
    Clear,
}

fn toggle(status: NativeGoalStatus) -> Option<(&'static str, NativeGoalAction)> {
    use NativeGoalStatus::*;
    match status {
        Active => Some(("Pause", NativeGoalAction::Pause)),
        Paused | Blocked | UsageLimited => Some(("Resume", NativeGoalAction::Resume)),
        Complete | BudgetLimited => None,
    }
}

fn valid(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && text.chars().count() <= MAX_THREAD_GOAL_OBJECTIVE_CHARS
}

impl Workspace {
    pub(crate) fn open_goal(
        &mut self,
        tab: usize,
        original: NativeGoal,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.activate(tab, w, cx);
        self.composition = None;
        self.switcher = Some(Switcher {
            query: original.objective.clone(),
            selection: 0..0,
            page: Page::Goal(Box::new(Dialog {
                tab,
                original,
                confirming: false,
                scroll: Default::default(),
                layout: Default::default(),
                focus: None,
                anchor: None,
            })),
            ..Default::default()
        });
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn goal_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Switcher {
            page: Page::Goal(dialog),
            query,
            ..
        }) = &mut self.switcher
        else {
            return;
        };
        let action = match action {
            Action::Cancel if dialog.confirming => {
                dialog.confirming = false;
                dialog.focus = None;
                cx.notify();
                return;
            }
            Action::Cancel => {
                self.dismiss_switcher(w, cx);
                return;
            }
            Action::Clear if dialog.confirming => NativeGoalAction::Clear,
            Action::Clear => {
                dialog.confirming = true;
                dialog.focus = Some(Action::Cancel);
                cx.notify();
                return;
            }
            Action::Toggle => {
                let Some((_, action)) = toggle(dialog.original.status) else {
                    return;
                };
                action
            }
            Action::Save
                if valid(query)
                    && !dialog.confirming
                    && query.trim() != dialog.original.objective =>
            {
                NativeGoalAction::Edit(query.trim().to_owned())
            }
            Action::Save => return,
        };
        let tab = dialog.tab;
        let expected = Box::new(dialog.original.clone());
        self.dismiss_switcher(w, cx);
        self.send_to(tab, NativeInput::Goal { expected, action });
    }

    pub(super) fn goal_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let s = self.switcher.as_mut().unwrap();
        let Page::Goal(dialog) = &mut s.page else {
            return false;
        };
        match k.key.as_str() {
            "escape" => self.goal_action(Action::Cancel, w, cx),
            "tab" => {
                let mut order = vec![Some(Action::Cancel)];
                if dialog.confirming {
                    order.push(Some(Action::Clear));
                } else {
                    order.insert(0, None);
                    if s.query.trim() == dialog.original.objective {
                        order.insert(1, Some(Action::Clear));
                        if toggle(dialog.original.status).is_some() {
                            order.insert(2, Some(Action::Toggle));
                        }
                    } else if valid(&s.query) {
                        order.push(Some(Action::Save));
                    }
                }
                let i = order
                    .iter()
                    .position(|item| *item == dialog.focus)
                    .unwrap_or(0);
                let step = if k.modifiers.shift {
                    order.len() - 1
                } else {
                    1
                };
                dialog.focus = order[(i + step) % order.len()];
            }
            "enter" | "space" if dialog.focus.is_some() => {
                let action = dialog.focus.unwrap();
                self.goal_action(action, w, cx);
            }
            _ if dialog.focus.is_some() => return true,
            _ if dialog.confirming => return true,
            "enter" if k.modifiers.secondary(cx) => self.goal_action(Action::Save, w, cx),
            "enter" => s.replace(None, "\n"),
            "up" | "down" => {
                if let Some(layout) = dialog.layout.borrow().as_ref()
                    && let Some(mut point) = layout.position_for_index(s.selection.end)
                {
                    point.y += layout.line_height() * if k.key == "up" { -0.5 } else { 1.5 };
                    let at = layout
                        .index_for_position(point)
                        .unwrap_or_else(|at| at)
                        .min(s.query.len());
                    if s.query.is_char_boundary(at) {
                        s.selection = at..at;
                    }
                }
            }
            "c" | "x" if k.modifiers.secondary(cx) && !s.selection.is_empty() => {
                cx.write_to_clipboard(ClipboardItem::new_string(
                    s.query[s.selection.clone()].into(),
                ));
                if k.key == "x" {
                    s.replace(None, "");
                }
            }
            _ => return s.edit_key(k, cx),
        }
        cx.notify();
        true
    }

    fn goal_field(&self, dialog: &Dialog, c: ChromeColors, cx: &Context<Self>) -> Stateful<Div> {
        let (value, range, marked) = self.document();
        let cursor = range.end;
        let selection = marked.unwrap_or(range);
        let highlight = (!selection.is_empty()).then_some((
            selection,
            HighlightStyle {
                background_color: Some(c.selected_ink.opacity(0.22).into()),
                ..Default::default()
            },
        ));
        let text = StyledText::new(format!("{value} ")).with_highlights(highlight);
        let layout = text.layout().clone();
        *dialog.layout.borrow_mut() = Some(layout.clone());
        let hit = layout.clone();
        let drag = layout.clone();
        div()
            .id("goal-editor")
            .role(Role::TextInput)
            .aria_label("Goal objective")
            .aria_value(value.clone())
            .when(dialog.focus.is_none(), |d| d.track_focus(&self.focus))
            .cursor_text()
            .min_h(px(76.))
            .max_h(px(200.))
            .overflow_y_scroll()
            .track_scroll(&dialog.scroll.handle)
            .rounded_lg()
            .bg(c.selected)
            .text_color(c.selected_ink)
            .p_3()
            .line_height(px(typography::PRIMARY_LINE))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                    if let Some(s) = &mut app.switcher
                        && app.composition.is_none()
                        && let Page::Goal(dialog) = &mut s.page
                    {
                        let at = hit
                            .index_for_position(e.position)
                            .unwrap_or_else(|n| n)
                            .min(value.len());
                        dialog.focus = None;
                        let anchor = if e.modifiers.shift {
                            s.selection.start
                        } else {
                            at
                        };
                        dialog.anchor = Some(anchor);
                        s.selection = anchor.min(at)..anchor.max(at);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |app, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left)
                    && let Some(s) = &mut app.switcher
                    && let Page::Goal(dialog) = &s.page
                    && let Some(anchor) = dialog.anchor
                {
                    let at = drag
                        .index_for_position(e.position)
                        .unwrap_or_else(|at| at)
                        .min(s.query.len());
                    if s.query.is_char_boundary(at) && s.query.is_char_boundary(anchor) {
                        s.selection = anchor.min(at)..anchor.max(at);
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|app, _, _, _| {
                    if let Some(Switcher {
                        page: Page::Goal(dialog),
                        ..
                    }) = &mut app.switcher
                    {
                        dialog.anchor = None;
                    }
                }),
            )
            .child(
                div()
                    .relative()
                    .child(text)
                    .when(dialog.focus.is_none(), |d| {
                        d.child(composer::caret(
                            layout,
                            cursor,
                            dialog.scroll.clone(),
                            c.selected_ink,
                        ))
                        .child(self.text_input_handler(cx).absolute().size_full())
                    }),
            )
    }

    pub(super) fn goal_view(
        &self,
        s: &Switcher,
        dialog: &Dialog,
        c: ChromeColors,
        cx: &Context<Self>,
    ) -> Div {
        let goal = &dialog.original;
        let dirty = s.query.trim() != goal.objective;
        let button = |name: &'static str, action: Action, enabled: bool| {
            control(name, name)
                .text_color(c.ink)
                .border_1()
                .border_color(transparent_black())
                .when(dialog.focus == Some(action), |d| {
                    d.track_focus(&self.focus).border_color(c.ink)
                })
                .when(!enabled, |d| d.opacity(0.45).cursor_default())
                .when(enabled, |d| {
                    d.on_click(cx.listener(move |app, _, w, cx| app.goal_action(action, w, cx)))
                })
        };
        let mut body = div()
            .id("goal-details")
            .role(Role::Dialog)
            .aria_label("Edit goal")
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .w(px(520.))
            .max_w_full()
            .max_h_full()
            .overflow_y_scroll()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .rounded(px(16.))
            .border_1()
            .border_color(c.border)
            .bg(c.panel)
            .shadow_lg()
            .text_color(c.ink)
            .text_size(px(typography::PRIMARY))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(typography::TITLE))
                    .child(if dialog.confirming {
                        "Clear this goal?"
                    } else {
                        goal_label(goal.status)
                    }),
            );
        let mut actions = div().flex().flex_wrap().items_center().gap_2();
        if dialog.confirming {
            body = body
                .child("This removes the goal from this thread. Your conversation stays intact.");
            actions = actions
                .justify_end()
                .child(button("Cancel", Action::Cancel, true))
                .child(
                    button("Clear goal", Action::Clear, true)
                        .bg(c.selected)
                        .text_color(c.selected_ink),
                );
        } else {
            let used = match goal.token_budget {
                Some(limit) => format!("{} / {limit}", goal.tokens_used),
                None => goal.tokens_used.to_string(),
            };
            body = body.child(self.goal_field(dialog, c, cx))
                .child(div().text_color(c.muted).text_size(px(typography::UI)).child(
                    if !valid(&s.query) {
                        format!("Enter an objective of 1 to {MAX_THREAD_GOAL_OBJECTIVE_CHARS} characters.")
                    } else if dirty {
                        crate::input::shortcut("⌘Enter to save · Esc to cancel", "Ctrl+Enter to save · Esc to cancel").into()
                    } else {
                        format!("{used} tokens · {}s elapsed", goal.time_used_seconds)
                    }
                ));
            actions = actions.child(button("Clear…", Action::Clear, !dirty));
            if let Some((name, _)) = toggle(goal.status) {
                actions = actions.child(button(name, Action::Toggle, !dirty));
            }
            actions = actions
                .child(div().flex_1())
                .child(button("Cancel", Action::Cancel, true))
                .child(
                    button("Save", Action::Save, dirty && valid(&s.query))
                        .bg(c.selected)
                        .text_color(c.selected_ink),
                );
        }
        self.switcher_overlay(cx)
            .items_center()
            .child(body.child(actions))
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_THREAD_GOAL_OBJECTIVE_CHARS, NativeGoalStatus::*, toggle, valid};

    #[test]
    fn validation_counts_characters_and_retains_line_breaks() {
        assert!(!valid("   \n"));
        assert!(valid("first\nsecond"));
        assert!(valid(&"é".repeat(MAX_THREAD_GOAL_OBJECTIVE_CHARS)));
        assert!(!valid(&"x".repeat(MAX_THREAD_GOAL_OBJECTIVE_CHARS + 1)));
    }

    #[test]
    fn available_actions_follow_goal_state() {
        assert_eq!(toggle(Active).unwrap().0, "Pause");
        for status in [Paused, Blocked, UsageLimited] {
            assert_eq!(toggle(status).unwrap().0, "Resume");
        }
        assert!(toggle(Complete).is_none());
        assert!(toggle(BudgetLimited).is_none());
    }
}
