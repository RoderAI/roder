use super::*;
use crate::theme::ChromeColors;
use layout::Divider;

pub(in crate::workspace) struct Resize {
    path: Vec<bool>,
    direction: Split,
    grab: Point<Pixels>,
}

fn cursor(direction: Split) -> CursorStyle {
    match direction {
        Split::Right => CursorStyle::ResizeColumn,
        Split::Down => CursorStyle::ResizeRow,
    }
}

impl Workspace {
    pub(super) fn with_dividers(
        &self,
        mut grid: Div,
        dividers: Vec<Divider>,
        area: Bounds<Pixels>,
        c: ChromeColors,
        cx: &Context<Self>,
    ) -> Div {
        for (
            i,
            Divider {
                rect,
                path,
                direction,
            },
        ) in dividers.into_iter().enumerate()
        {
            let center =
                area.origin + point(px(rect.x + rect.width / 2.), px(rect.y + rect.height / 2.));
            let vertical = direction == Split::Right;
            let grabbed = self.resizing.as_ref().is_some_and(|r| r.path == path);
            grid = grid.child(
                div()
                    .id(("divider", i))
                    .role(Role::Splitter)
                    .aria_label(if vertical {
                        "Resize columns"
                    } else {
                        "Resize rows"
                    })
                    .absolute()
                    .left(px(rect.x))
                    .top(px(rect.y))
                    .w(px(rect.width))
                    .h(px(rect.height))
                    .cursor(cursor(direction))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(grabbed, |d| d.bg(c.ink.opacity(0.12)))
                    .hover(move |d| d.bg(c.ink.opacity(0.09)))
                    .child(
                        div()
                            .rounded_full()
                            .bg(c.muted.opacity(if grabbed { 0.95 } else { 0.5 }))
                            .w(px(if vertical { 2. } else { 26. }))
                            .h(px(if vertical { 26. } else { 2. })),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |app, e: &MouseDownEvent, w, cx| {
                            cx.stop_propagation();
                            w.prevent_default();
                            app.resizing = Some(Resize {
                                path: path.clone(),
                                direction,
                                grab: e.position - center,
                            });
                            cx.notify();
                        }),
                    ),
            );
        }
        if let Some(resize) = &self.resizing {
            // Keep the pointer captured beyond the thin divider, including
            // when dragging through a composer or over the edge of the grid.
            grid = grid.child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .cursor(cursor(resize.direction))
                    .on_mouse_move(cx.listener(move |app, e: &MouseMoveEvent, _, cx| {
                        if e.pressed_button == Some(MouseButton::Left) {
                            app.drag_divider(e.position, area);
                        } else if app.resizing.take().is_some() {
                            app.persist();
                        }
                        cx.notify();
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |app, e: &MouseUpEvent, _, cx| {
                            app.end_resize(e.position, area, cx)
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(move |app, e: &MouseUpEvent, _, cx| {
                            app.end_resize(e.position, area, cx)
                        }),
                    ),
            );
        }
        grid
    }

    fn drag_divider(&mut self, position: Point<Pixels>, area: Bounds<Pixels>) {
        if let Some(drag) = &self.resizing
            && let Some(p) = self.projects.iter_mut().find(|p| p.selected == self.active)
        {
            let relative = position - drag.grab - area.origin;
            p.panes.resize(
                &drag.path,
                relative.x.into(),
                relative.y.into(),
                area.size.width.into(),
                area.size.height.into(),
            );
        }
    }

    fn end_resize(
        &mut self,
        position: Point<Pixels>,
        area: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.drag_divider(position, area);
        self.resizing = None;
        self.persist();
        cx.notify();
    }
}
