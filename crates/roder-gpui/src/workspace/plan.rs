use super::*;
use crate::{icons::Tip, theme::ChromeColors, typography};
use roder_tui::{PlanItem, PlanStatus};

fn progress(steps: &[PlanItem]) -> (usize, usize) {
    (
        steps
            .iter()
            .filter(|step| step.status == PlanStatus::Completed)
            .count(),
        steps.len(),
    )
}

impl Workspace {
    pub(super) fn active_plan(&self) -> Option<&NativeViewState> {
        self.tabs
            .iter()
            .find(|tab| tab.id == self.active)?
            .frame
            .as_deref()
            .filter(|frame| !frame.plan_steps.is_empty())
    }

    pub(crate) fn close_plan(&mut self, cx: &mut Context<Self>) {
        if self.plan_open {
            self.plan_open = false;
            cx.notify();
        }
    }

    pub(super) fn plan_button(
        &self,
        available: Pixels,
        c: ChromeColors,
        cx: &Context<Self>,
    ) -> Option<(Pixels, Stateful<Div>)> {
        let frame = self.active_plan()?;
        let (done, total) = progress(&frame.plan_steps);
        let compact = available < px(410.);
        let width = px(if compact { 50. } else { 84. });
        let tip = frame
            .plan_steps
            .iter()
            .find(|item| item.status == PlanStatus::InProgress)
            .map_or_else(
                || format!("Plan · {done}/{total}"),
                |item| format!("Plan · {done}/{total}\n{}", item.step),
            );
        let open = self.plan_open;
        let button = div()
            .id("toggle-plan")
            .role(Role::Button)
            .aria_label(format!("Plan, {done} of {total} completed"))
            .aria_expanded(open)
            .cursor_pointer()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .gap_1()
            .w(width)
            .h(px(28.))
            .rounded_full()
            .text_size(px(typography::UI))
            .text_color(c.ink)
            .bg(c.ink.opacity(if open { 0.14 } else { 0.06 }))
            .hover(move |d| d.bg(c.ink.opacity(0.12)))
            .when(!compact, |d| d.child("Plan"))
            .child(
                div()
                    .truncate()
                    .text_color(c.muted)
                    .child(format!("{done}/{total}")),
            )
            .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone(), c)).into())
            .on_click(cx.listener(move |app, _, _, cx| {
                app.plan_open = !open;
                cx.notify();
            }));
        Some((width + px(4.), button))
    }
}

#[cfg(test)]
mod tests {
    use super::{PlanItem, PlanStatus::*, progress};

    #[test]
    fn plan_counter_only_counts_completed_steps() {
        let mut steps = [Completed, Pending, InProgress, Blocked].map(|status| PlanItem {
            step: String::new(),
            status,
        });
        assert_eq!(progress(&steps), (1, 4));
        steps[2].status = Completed;
        assert_eq!(progress(&steps), (2, 4));
    }
}
