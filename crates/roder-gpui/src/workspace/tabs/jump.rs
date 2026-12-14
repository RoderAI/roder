use super::*;
use crate::workspace::{activity::Activity, alerts::Alert};

struct Picker {
    workspace: WeakEntity<Workspace>,
    project: usize,
    order: Vec<usize>,
    description: String,
    colors: ChromeColors,
    inset: Pixels,
    dismissed: bool,
}

pub(in crate::workspace) fn priority(alert: Option<Alert>, working: bool, selected: bool) -> u8 {
    match alert {
        Some(Alert::Request(_)) => 0,
        _ if working => 1,
        Some(Alert::Completed) => 2,
        _ if selected => 3,
        _ => 4,
    }
}

pub(super) fn picker(
    workspace: WeakEntity<Workspace>,
    project: usize,
    description: String,
    colors: ChromeColors,
    window: &Window,
    cx: &mut App,
) -> AnyView {
    let Some(owner) = workspace.upgrade() else {
        return cx.new(|_| Tip(description, colors)).into();
    };
    let app = owner.read(cx);
    let selected = app
        .projects
        .iter()
        .find(|p| p.id == project)
        .map(|p| p.selected);
    // Freeze the order on hover so status updates never change the click target.
    let mut tabs: Vec<_> = app
        .tabs
        .iter()
        .filter(|t| t.project_id == project)
        .collect();
    tabs.sort_by_key(|t| priority(t.alert(), working(t), Some(t.id) == selected));
    let order = tabs.iter().map(|t| t.id).collect();
    // GPUI anchors tooltips at the pointer. Keep the card below the controls,
    // with a transparent bridge so moving into the list doesn't dismiss it.
    let inset = (px(crate::titlebar::HEIGHT) - window.mouse_position().y).max(px(0.));
    cx.new(|cx| {
        cx.observe(&owner, |_: &mut Picker, _, cx| cx.notify())
            .detach();
        Picker {
            workspace,
            project,
            order,
            description,
            colors,
            inset,
            dismissed: false,
        }
    })
    .into()
}

fn working(tab: &Tab) -> bool {
    tab.frame.as_ref().is_some_and(|f| f.working)
}

pub(in crate::workspace) fn status(tab: &Tab) -> &'static str {
    if tab.is_terminal() {
        "Terminal"
    } else if tab.error.is_some() {
        "Offline"
    } else if let Some(alert) = tab.alert() {
        alert.label()
    } else if working(tab) {
        "Working"
    } else if tab.frame.is_none() {
        "Opening"
    } else if tab
        .saved
        .as_ref()
        .is_some_and(|s| !s.draft.is_empty() || !s.images.is_empty())
    {
        "Draft"
    } else {
        "Idle"
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(owner) = self.workspace.upgrade() else {
            return div();
        };
        let app = owner.read(cx);
        let Some(project) = app.projects.iter().find(|p| p.id == self.project) else {
            return div();
        };
        if self.dismissed || app.project_menu.is_some() || app.switcher.is_some() {
            return div();
        }
        let c = self.colors;
        let mut list = div()
            .id("jump-threads")
            .overflow_y_scroll()
            .max_h(px(320.).min(window.viewport_size().height * 0.6));
        for &id in &self.order {
            let Some(tab) = app
                .tabs
                .iter()
                .find(|t| t.id == id && t.project_id == self.project)
            else {
                continue;
            };
            let selected = project.selected == id;
            let title = tab.title();
            let state = status(tab);
            let ink = if selected { c.selected_ink } else { c.ink };
            let icon = if working(tab) {
                Activity(ink).into_any_element()
            } else {
                (if selected {
                    Icon::Check
                } else {
                    Icon::Conversation
                })
                .draw(ink)
                .size(px(14.))
                .into_any_element()
            };
            list = list.child(
                div()
                    .id(("jump-thread", id))
                    .role(Role::Button)
                    .aria_label(format!("{title}, {state}"))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(34.))
                    .px_2()
                    .rounded_md()
                    .text_color(ink)
                    .when(selected, |d| d.bg(c.selected))
                    .hover(move |d| d.bg(c.selected).text_color(c.selected_ink))
                    .child(icon)
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(typography::SMALL))
                            .child(state),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.dismissed = true;
                        cx.notify();
                        let _ = this.workspace.update(cx, |app, cx| {
                            if app
                                .tabs
                                .iter()
                                .any(|t| t.id == id && t.project_id == this.project)
                            {
                                app.open_thread_row(id, window, cx);
                            }
                        });
                    })),
            );
        }
        let card = div()
            .occlude()
            .rounded_lg()
            .shadow_lg()
            .border_1()
            .border_color(c.border)
            .bg(c.panel)
            .text_color(c.ink)
            .text_size(px(typography::UI))
            .w(px(350.).min(window.viewport_size().width * 0.9))
            .p_1()
            .child(
                div()
                    .px_2()
                    .py_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(project.tab_label(&app.projects)),
            )
            .child(
                div()
                    .px_2()
                    .pb_1()
                    .text_size(px(typography::SMALL))
                    .text_color(c.muted)
                    .truncate()
                    .child(self.description.clone()),
            )
            .child(list);
        div().pt(self.inset).child(card)
    }
}

#[cfg(test)]
mod tests {
    use super::{Alert, priority};
    use roder_tui::NativeAttention;

    #[test]
    fn requests_and_live_work_precede_unread_and_idle_threads() {
        let request = Some(Alert::Request(NativeAttention::Approval));
        let ranks = [
            priority(request, false, false),
            priority(None, true, false),
            priority(Some(Alert::Completed), false, false),
            priority(None, false, true),
            priority(None, false, false),
        ];
        assert!(ranks.windows(2).all(|pair| pair[0] < pair[1]));
    }
}
