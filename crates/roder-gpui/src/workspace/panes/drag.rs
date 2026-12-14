use super::*;
use crate::theme::ChromeColors;

impl Workspace {
    // Cover the grid so controls underneath cannot consume a drag. Track the
    // last drag point because a background window can lose its pointer on release.
    pub(super) fn swap_overlay(
        &self,
        panes: Vec<(usize, Rect)>,
        area: Bounds<Pixels>,
        colors: ChromeColors,
        cx: &Context<Self>,
    ) -> Div {
        let mut overlay = div().absolute().inset_0().occlude().cursor_grab();
        for &(target, rect) in &panes {
            if target != self.active {
                overlay = overlay.child(
                    div()
                        .absolute()
                        .left(px(rect.x))
                        .top(px(rect.y))
                        .w(px(rect.width))
                        .h(px(rect.height))
                        .rounded(px(9.))
                        .hover(move |d| {
                            d.bg(colors.ink.opacity(0.07))
                                .border_2()
                                .border_color(colors.ink.opacity(0.65))
                        }),
                );
            }
        }
        let release =
            move |app: &mut Self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>| {
                let Some(last) = app.moving_pane.take() else {
                    return;
                };
                let position = if event.position == point(px(-1.), px(-1.)) {
                    last
                } else {
                    event.position
                };
                let pos = position - area.origin;
                let active = app.active;
                if let Some(&(target, _)) = panes.iter().find(|(_, r)| {
                    Bounds::new(point(px(r.x), px(r.y)), size(px(r.width), px(r.height)))
                        .contains(&pos)
                }) && let Some(p) = app.projects.iter_mut().find(|p| p.selected == active)
                    && !p.zoomed
                    && p.panes.swap(active, target)
                {
                    app.persist();
                }
                cx.notify();
            };
        overlay
            .on_mouse_move(cx.listener(|app, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    app.moving_pane = Some(event.position);
                } else {
                    app.moving_pane = None;
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(release.clone()))
            .on_mouse_up_out(MouseButton::Left, cx.listener(release))
    }
}
