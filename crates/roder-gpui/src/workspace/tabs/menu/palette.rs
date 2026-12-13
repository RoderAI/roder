use super::{Selection, Workspace};
use crate::{
    icons::Icon,
    theme::{ChromeColors, readable_ink},
    typography,
    workspace::labels::Label,
};
use gpui::{prelude::*, *};

fn caption(current: Option<Label>, selected: Selection) -> String {
    match selected {
        Selection::Color(None) => "Clear label".into(),
        Selection::Color(Some(color)) => {
            let verb = if current == Some(color) {
                "Remove"
            } else if current.is_some() {
                "Change to"
            } else {
                "Add"
            };
            format!("{verb} “{}”", color.name())
        }
        Selection::Action(_) => {
            current.map_or_else(|| "Label".into(), |c| format!("{} label", c.name()))
        }
    }
}

fn swatch(color: Option<Label>, current: Option<Label>, focused: bool, c: ChromeColors) -> Div {
    let fill = color.map_or(c.panel, |label| label.ink(c.panel));
    let icon = match color {
        None => Some(Icon::Close),
        Some(_) if current == color => Some(Icon::Check),
        Some(_) if focused => Some(Icon::Plus),
        _ => None,
    };
    let ink = readable_ink(fill, rgb(0xffffff), rgb(0));
    div()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .size(px(if focused { 19. } else { 15. }))
        .bg(fill)
        .border_1()
        .border_color(if color.is_some() {
            rgb(0).opacity(0.12)
        } else {
            c.muted
        })
        .when_some(icon, |d, icon| d.child(icon.draw(ink).size(px(13.))))
}

pub(super) fn palette(
    selected: Selection,
    current: Option<Label>,
    colors: ChromeColors,
    cx: &Context<Workspace>,
) -> Div {
    let mut row = div().flex().items_center().justify_between();
    for (index, color) in Selection::swatches().enumerate() {
        let choice = Selection::Color(color);
        let focused = selected == choice;
        let label = color.map_or_else(|| "Clear label".into(), |c| format!("{} label", c.name()));
        row = row.child(
            div()
                .id(("label-swatch", index))
                .role(Role::Button)
                .aria_label(label)
                .aria_selected(color.is_some() && current == color)
                .flex()
                .items_center()
                .justify_center()
                .size(px(25.))
                .rounded_full()
                .cursor_pointer()
                .when(focused, |d| {
                    d.aria_active_descendant()
                        .border_1()
                        .border_color(colors.ink)
                })
                .child(swatch(color, current, focused, colors))
                .on_hover(cx.listener(move |app, hovered: &bool, _, cx| {
                    if *hovered {
                        app.select_action(choice, cx);
                    }
                }))
                .on_click(cx.listener(move |app, _, w, cx| {
                    app.run_action(choice, w, cx);
                    cx.stop_propagation();
                })),
        );
    }
    div()
        .flex()
        .flex_col()
        .px(px(5.))
        .py(px(3.))
        .gap(px(3.))
        .child(row)
        .child(
            div()
                .pl(px(5.))
                .text_color(colors.muted)
                .text_size(px(typography::UI))
                .line_height(px(17.))
                .child(caption(current, selected)),
        )
}
