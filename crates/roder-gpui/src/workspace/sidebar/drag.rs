use super::ThreadKey;
use crate::workspace::labels::Label;
use crate::{icons::Icon, theme::ChromeColors, typography, workspace::Workspace};
use gpui::{prelude::*, *};
use std::rc::Rc;
use std::time::Instant;

/// A dragged row. Drop it on another row to reorder, or on a pane to split.
pub(in crate::workspace) struct Moving {
    pub workspace: EntityId,
    pub project: usize,
    /// Set for open threads and terminals.
    pub tab: Option<usize>,
    /// Terminals and threads still attaching cannot be reordered.
    pub key: Option<Rc<ThreadKey>>,
    pub title: String,
}

pub(super) fn draggable(
    row: Stateful<Div>,
    project: usize,
    (tab, key): (Option<usize>, Option<&ThreadKey>),
    title: String,
    color: Option<Label>,
    colors: ChromeColors,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    let workspace = cx.entity();
    let scope = workspace.entity_id();
    let destination = key.cloned().map(Rc::new);
    let source = Moving {
        workspace: scope,
        project,
        tab,
        key: destination.clone(),
        title: title.clone(),
    };
    let row = row.cursor_grab().on_drag(source, move |_, _, _, cx| {
        let viewport = workspace
            .read(cx)
            .projects
            .iter()
            .find(|p| p.id == project)
            .map(|p| p.scroll.0.borrow().base_handle.clone())
            .unwrap_or_default();
        cx.new(|_| Preview {
            viewport,
            title: title.clone(),
            color,
            colors,
            last_frame: Instant::now(),
        })
    });
    let Some(destination) = destination else {
        return row;
    };
    let target = destination.clone();
    row.can_drop(move |value, _, _| {
        value.downcast_ref::<Moving>().is_some_and(|moving| {
            moving.workspace == scope
                && moving.project == project
                && moving.key.as_ref().is_some_and(|key| *key != target)
        })
    })
    .drag_over::<Moving>(move |d, _, _, _| d.border_1().border_color(colors.ink.opacity(0.72)))
    .on_drop(cx.listener(move |app, moving: &Moving, _, cx| {
        if let Some(key) = &moving.key {
            app.move_thread(project, key, &destination, cx);
        }
    }))
}

struct Preview {
    viewport: ScrollHandle,
    title: String,
    color: Option<Label>,
    colors: ChromeColors,
    last_frame: Instant,
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // The preview survives the source row scrolling out of the virtual list.
        let bounds = self.viewport.bounds();
        let cursor = window.mouse_position();
        let now = Instant::now();
        let elapsed = (now - self.last_frame).as_secs_f32().min(0.05);
        self.last_frame = now;
        if bounds.contains(&cursor) {
            let speed = edge_speed(cursor.y - bounds.top(), bounds.size.height);
            let mut offset = self.viewport.offset();
            let y = (offset.y + speed * elapsed).clamp(-self.viewport.max_offset().y, px(0.));
            if offset.y != y {
                offset.y = y;
                self.viewport.set_offset(offset);
                window.request_animation_frame();
            }
        }

        let c = self.colors;
        div()
            .mt(px(4.))
            .ml(px(6.))
            .w((bounds.size.width - px(12.)).max(px(120.)))
            .h(px(28.))
            .flex()
            .items_center()
            .px_2()
            .gap_1()
            .rounded(px(9.))
            .shadow_md()
            .border_1()
            .border_color(c.selected_ink.opacity(0.20))
            .bg(c.selected)
            .text_color(c.selected_ink)
            .text_size(px(typography::UI))
            .font_weight(FontWeight::MEDIUM)
            .child(Icon::Grip.draw(c.selected_ink.opacity(0.7)).size(px(12.)))
            .when_some(self.color, |d, color| d.child(color.marker(c.selected)))
            .child(div().min_w_0().truncate().child(self.title.clone()))
    }
}

fn edge_speed(y: Pixels, height: Pixels) -> Pixels {
    let edge = px(28.).min(height / 3.);
    ((edge - y).max(px(0.)) - (y - height + edge).max(px(0.))) * 16.
}

#[cfg(test)]
mod tests {
    use super::{edge_speed, px};

    #[test]
    fn drag_scroll_accelerates_at_the_edges_and_leaves_the_middle_still() {
        let h = px(220.);
        assert!(edge_speed(px(3.), h) > edge_speed(px(17.), h));
        assert!(edge_speed(px(17.), h) > px(0.));
        assert_eq!(edge_speed(px(30.), h), px(0.));
        assert_eq!(edge_speed(px(190.), h), px(0.));
        assert_eq!(edge_speed(px(217.), h), -edge_speed(px(3.), h));
        assert_eq!(edge_speed(px(20.), px(40.)), px(0.));
    }
}
