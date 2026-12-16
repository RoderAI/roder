use super::*;
use crate::icons::{Icon, Tip};
use crate::theme::{ChromeColors, readable_ink};
use roder_tui::{NativeGoal, NativeGoalAction, NativeGoalStatus, PlanItem, PlanStatus};

pub(crate) fn goal_toggle(status: NativeGoalStatus) -> Option<(&'static str, NativeGoalAction)> {
    use NativeGoalStatus::*;
    match status {
        Active => Some(("Pause", NativeGoalAction::Pause)),
        Paused | Blocked | UsageLimited => Some(("Resume", NativeGoalAction::Resume)),
        Complete | BudgetLimited => None,
    }
}

pub(crate) fn goal_label(status: NativeGoalStatus) -> &'static str {
    match status {
        NativeGoalStatus::Active => "Goal",
        NativeGoalStatus::Paused => "Goal paused",
        NativeGoalStatus::Blocked => "Goal blocked",
        NativeGoalStatus::Complete => "Goal complete",
        NativeGoalStatus::BudgetLimited => "Goal at budget",
        NativeGoalStatus::UsageLimited => "Goal at usage limit",
    }
}

pub(crate) const GOAL_HEIGHT: f32 = 30.;

pub(super) fn goal(
    goal: &NativeGoal,
    c: ChromeColors,
    composer: bool,
    tab: usize,
    cx: &Context<Workspace>,
) -> impl IntoElement + use<> {
    let ink = if composer { c.selected_ink } else { c.ink };
    let base = if composer { c.selected } else { c.panel };
    let muted = readable_ink(base.blend(ink.opacity(0.09)), c.muted, c.muted);
    let label = goal_label(goal.status);
    let objective = goal
        .objective
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let details = goal.clone();
    let edit = div()
        .id(("goal", tab))
        .role(Role::Button)
        .aria_label(format!("Edit {label}: {objective}"))
        .cursor_pointer()
        .focusable()
        .tab_stop(true)
        .focus_visible(move |d| d.border_color(ink))
        .flex()
        .flex_1()
        .items_center()
        .min_w_0()
        .gap_2()
        .px_2()
        .h_full()
        .rounded(px(11.))
        .border_1()
        .border_color(transparent_black())
        .hover(move |d| d.bg(ink.opacity(0.05)))
        .text_color(ink)
        .text_size(px(typography::UI))
        .line_height(px(18.))
        .child(Icon::Pin.draw(ink).size(px(13.)))
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
                .child(label),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .truncate()
                .text_color(muted)
                .child(objective),
        )
        .child(Icon::Pencil.draw(muted).size(px(14.)).flex_none())
        .on_click(cx.listener(move |app, _, w, cx| {
            cx.stop_propagation();
            app.open_goal(tab, details.clone(), w, cx);
        }));
    div()
        .flex()
        .flex_none()
        .items_center()
        .min_w_0()
        .h(px(GOAL_HEIGHT))
        .rounded(px(12.))
        .border_1()
        .border_color(ink.opacity(0.07))
        .bg(base.blend(ink.opacity(0.045)))
        .child(edit)
        .when_some(goal_toggle(goal.status), |row, (name, action)| {
            let icon = if matches!(action, NativeGoalAction::Pause) {
                Icon::Pause
            } else {
                Icon::Play
            };
            let expected = goal.clone();
            let title = format!("{name} goal");
            row.pr(px(2.)).child(
                div()
                    .id(("goal-toggle", tab))
                    .role(Role::Button)
                    .aria_label(title.clone())
                    .tooltip(move |_, cx| cx.new(|_| Tip(title.clone(), c)).into())
                    .cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(26.))
                    .rounded(px(9.))
                    .border_1()
                    .border_color(transparent_black())
                    .focus_visible(move |d| d.border_color(ink))
                    .hover(move |d| d.bg(ink.opacity(0.09)))
                    .child(icon.draw(ink))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        if let Some((_, action)) = goal_toggle(expected.status) {
                            app.send_to(
                                tab,
                                NativeInput::Goal {
                                    expected: Box::new(expected.clone()),
                                    action,
                                },
                            );
                        }
                    })),
            )
        })
}

fn step(index: usize, item: &PlanItem, c: ChromeColors, accent: Rgba) -> Div {
    use PlanStatus::*;
    let (label, tint) = match item.status {
        Completed => (
            "Completed",
            readable_ink(c.panel, rgb(0x73d8aa), rgb(0x16704d)),
        ),
        InProgress => ("In progress", accent),
        Pending => ("Pending", c.muted),
        Blocked => (
            "Blocked",
            readable_ink(c.panel, rgb(0xffb28a), rgb(0x983f12)),
        ),
    };
    let mark = div()
        .size(px(14.))
        .flex_none()
        .mt(px(2.))
        .rounded(px(4.))
        .border_1()
        .border_color(tint)
        .flex()
        .items_center()
        .justify_center()
        .when(item.status == Completed, |d| {
            d.bg(tint).child(Icon::Check.draw(c.panel).size(px(12.)))
        })
        .when(item.status == InProgress, |d| {
            d.child(div().rounded(px(2.)).size(px(7.)).bg(tint))
        })
        .when(item.status == Blocked, |d| {
            d.child(Icon::Close.draw(tint).size(px(12.)))
        });
    div()
        .flex()
        .items_start()
        .gap_2()
        .px_2()
        .py(px(3.))
        .rounded_md()
        .text_size(px(typography::UI))
        .line_height(px(18.))
        .text_color(c.ink)
        .when(item.status == InProgress, |d| {
            d.bg(tint.opacity(0.09)).font_weight(FontWeight::SEMIBOLD)
        })
        .when(item.status == Completed, |d| d.text_color(c.muted))
        .child(mark)
        .child(
            div()
                .id(("plan-step", index))
                .role(Role::Label)
                .aria_label(format!("{label}: {}", item.step))
                .flex_1()
                .min_w_0()
                .child(item.step.clone()),
        )
        .when(item.status == Blocked, |d| {
            d.child(div().flex_none().text_color(tint).child(label))
        })
}

pub(crate) fn plan(
    s: &NativeViewState,
    c: ChromeColors,
    size: Size<Pixels>,
    cx: &Context<Workspace>,
) -> Div {
    let total = s.plan_steps.len();
    let done = s
        .plan_steps
        .iter()
        .filter(|i| i.status == PlanStatus::Completed)
        .count();
    let accent = if s.custom_theme() {
        rgb(theme::color(s.accent, 0xf38ace))
    } else {
        c.ink
    };
    let accent = readable_ink(c.panel, accent, accent);
    let header = div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .px_2()
        .h(px(32.))
        .text_color(c.ink)
        .text_size(px(typography::UI))
        .child(
            div()
                .flex_1()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Plan"),
        )
        .when(size.width > px(310.), |d| {
            d.child(
                div()
                    .w(px(68.))
                    .h(px(4.))
                    .rounded_full()
                    .bg(c.ink.opacity(0.14))
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(accent)
                            .w(relative(done as f32 / total as f32)),
                    ),
            )
        })
        .child(
            div()
                .flex_none()
                .text_color(c.muted)
                .child(format!("{done}/{total}")),
        )
        .child(
            crate::icons::button(
                "close-plan",
                Icon::Close,
                "Close plan",
                "Close plan (Esc)",
                c,
            )
            .on_click(cx.listener(|app, _, _, cx| app.close_plan(cx))),
        );
    div()
        .absolute()
        .right_2()
        .top_2()
        .on_mouse_down_out(cx.listener(|app, e: &MouseDownEvent, _, cx| {
            // Let the toolbar trigger handle its own second click.
            if e.position.y >= px(crate::titlebar::HEIGHT) {
                app.close_plan(cx);
            }
        }))
        .w(px(420.).min((size.width - px(16.)).max(px(0.))))
        .rounded(px(16.))
        .p_2()
        .occlude()
        .shadow_lg()
        .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
        .bg(c.panel)
        .border_1()
        .border_color(c.border)
        .child(header)
        .child(
            div()
                .id("plan")
                .role(Role::Group)
                .aria_label("Plan steps")
                .max_h(px(360.).min(size.height * 0.45))
                .overflow_y_scroll()
                .children(
                    s.plan_steps
                        .iter()
                        .enumerate()
                        .map(|(index, item)| step(index, item, c, accent)),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::{NativeGoalAction, NativeGoalStatus, goal_label, goal_toggle};

    #[test]
    fn inline_and_editor_controls_follow_goal_state() {
        use NativeGoalStatus::*;
        assert!(matches!(
            goal_toggle(Active),
            Some(("Pause", NativeGoalAction::Pause))
        ));
        for status in [Paused, Blocked, UsageLimited] {
            assert!(matches!(
                goal_toggle(status),
                Some(("Resume", NativeGoalAction::Resume))
            ));
        }
        assert!(goal_toggle(Complete).is_none());
        assert!(goal_toggle(BudgetLimited).is_none());
    }

    #[test]
    fn stopped_goals_are_not_presented_as_active() {
        use NativeGoalStatus::*;
        for state in [Paused, Blocked, Complete, BudgetLimited, UsageLimited] {
            assert_ne!(goal_label(state), goal_label(Active));
        }
    }
}
