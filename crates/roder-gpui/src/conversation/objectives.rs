use super::*;
use crate::icons::Icon;
use crate::theme::{ChromeColors, readable_ink};
use roder_tui::{NativeGoal, NativeGoalStatus, PlanItem, PlanStatus};

fn goal_label(status: NativeGoalStatus) -> &'static str {
    match status {
        NativeGoalStatus::Active => "Goal",
        NativeGoalStatus::Paused => "Goal paused",
        NativeGoalStatus::Blocked => "Goal blocked",
        NativeGoalStatus::Complete => "Goal complete",
        NativeGoalStatus::BudgetLimited => "Goal at budget",
        NativeGoalStatus::UsageLimited => "Goal at usage limit",
    }
}

struct GoalDetails(NativeGoal, ChromeColors);

impl Render for GoalDetails {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let Self(goal, c) = self;
        let usage = match goal.token_budget {
            Some(limit) => format!("{} / {limit} tokens", goal.tokens_used),
            None => format!("{} tokens", goal.tokens_used),
        };
        let commands = match goal.status {
            NativeGoalStatus::Active => "/goal edit   /goal pause   /goal clear",
            NativeGoalStatus::Paused
            | NativeGoalStatus::Blocked
            | NativeGoalStatus::UsageLimited => "/goal edit   /goal resume   /goal clear",
            _ => "/goal edit   /goal clear",
        };
        div()
            .id("goal-details")
            .occlude()
            .rounded_lg()
            .border_1()
            .border_color(c.border)
            .bg(c.panel)
            .shadow_md()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .w(px(400.).min(window.viewport_size().width * 0.9))
            .text_color(c.ink)
            .text_size(px(typography::UI))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(goal_label(goal.status)),
            )
            .child(
                div()
                    .id("goal-objective")
                    .max_h(window.viewport_size().height * 0.35)
                    .overflow_y_scroll()
                    .child(goal.objective.clone()),
            )
            .child(
                div()
                    .text_color(c.muted)
                    .child(format!("{usage} · {}s elapsed", goal.time_used_seconds)),
            )
            .child(div().text_size(px(typography::SMALL)).child(commands))
    }
}

pub(super) fn goal(goal: &NativeGoal, c: ChromeColors, composer: bool) -> impl IntoElement + use<> {
    let ink = if composer { c.selected_ink } else { c.ink };
    let label = goal_label(goal.status);
    let objective = goal
        .objective
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let details = goal.clone();
    div()
        .id("goal")
        .role(Role::Status)
        .aria_label(format!("{label}: {objective}"))
        .flex()
        .flex_none()
        .items_center()
        .min_w_0()
        .gap_2()
        .px_2()
        .h(px(24.))
        .border_b_1()
        .border_color(ink.opacity(0.14))
        .text_color(ink)
        .text_size(px(typography::UI))
        .child(Icon::Pin.draw(ink).size(px(13.)))
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
                .child(label),
        )
        .child(div().min_w_0().flex_1().truncate().child(objective))
        .hoverable_tooltip(move |_, cx| cx.new(|_| GoalDetails(details.clone(), c)).into())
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

pub(super) fn plan(
    s: &NativeViewState,
    pane: &Viewport<'_>,
    c: ChromeColors,
    accent: Rgba,
    cx: &Context<Workspace>,
) -> Div {
    let total = s.plan_steps.len();
    let done = s
        .plan_steps
        .iter()
        .filter(|i| i.status == PlanStatus::Completed)
        .count();
    let open = s.plan_expanded;
    let id = pane.tab;
    let accent = readable_ink(c.panel, accent, accent);
    let arrow = if open {
        Icon::Chevron
    } else {
        Icon::ChevronRight
    };
    let header = div()
        .id("toggle-plan")
        .role(Role::Button)
        .aria_label(format!("Plan, {done} of {total} completed"))
        .aria_expanded(open)
        .cursor_pointer()
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .h(px(28.))
        .rounded_md()
        .hover(move |d| d.bg(c.ink.opacity(0.06)))
        .text_color(c.ink)
        .text_size(px(typography::UI))
        .child(arrow.draw(c.muted).size(px(13.)))
        .child(div().font_weight(FontWeight::SEMIBOLD).child("Plan"))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(c.muted)
                .when(!open, |d| {
                    d.children(
                        s.plan_steps
                            .iter()
                            .find(|i| i.status == PlanStatus::InProgress)
                            .map(|i| i.step.clone()),
                    )
                }),
        )
        .when(pane.width > px(310.), |d| {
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
        .on_click(cx.listener(move |app, _, _, _| {
            app.send_to(
                id,
                NativeInput::Event(key(KeyCode::Char('t'), KeyModifiers::CONTROL)),
            )
        }));
    div()
        .rounded(px(12.))
        .p_1()
        .bg(c.panel)
        .border_1()
        .border_color(c.border)
        .child(header)
        .when(open, |d| {
            d.child(
                div()
                    .id("plan")
                    .max_h(px(144.).min(pane.height * 0.2))
                    .overflow_y_scroll()
                    .children(
                        s.plan_steps
                            .iter()
                            .enumerate()
                            .map(|(index, item)| step(index, item, c, accent)),
                    ),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::{NativeGoalStatus, goal_label};

    #[test]
    fn stopped_goals_are_not_presented_as_active() {
        use NativeGoalStatus::*;
        for state in [Paused, Blocked, Complete, BudgetLimited, UsageLimited] {
            assert_ne!(goal_label(state), goal_label(Active));
        }
    }
}
