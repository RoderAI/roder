use super::*;
use crate::{
    icons::{Icon, button},
    theme::ChromeColors,
};

pub(crate) const HEIGHT: f32 = 38.;

pub(super) fn strip(
    state: &NativeViewState,
    tab: usize,
    colors: ChromeColors,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    let mut image_index = 0;
    div()
        .id("attachments")
        .w_full()
        .min_w_0()
        .h(px(HEIGHT))
        .flex_none()
        .flex()
        .gap_2()
        .overflow_x_scroll()
        .children(
            state
                .attachments
                .iter()
                .enumerate()
                .map(|(i, (name, path, image))| {
                    let label = name.clone();
                    let image_path = path.as_ref().filter(|_| *image);
                    let caption = image_path.map_or_else(
                        || name.clone(),
                        |path| crate::images::caption(path, image_index),
                    );
                    image_index += usize::from(*image);
                    let remove = format!("Remove {caption}");
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap_1()
                        .max_w(px(224.))
                        .pl_2()
                        .pr_1()
                        .rounded(px(8.))
                        .bg(colors.selected_ink.opacity(0.08))
                        .when_some(image_path.cloned(), |d, path| {
                            d.child(
                                crate::images::thumbnail(("attachment", i), path, 30.).w(px(30.)),
                            )
                        })
                        .child(div().min_w_0().truncate().child(caption))
                        .child(
                            button(
                                ("remove-attachment", i),
                                Icon::Trash,
                                remove.clone(),
                                remove,
                                ChromeColors {
                                    ink: colors.selected_ink,
                                    ..colors
                                },
                            )
                            .on_click(cx.listener(
                                move |app, _, _, _| {
                                    app.send_to(
                                        tab,
                                        NativeInput::RemoveAttachment(i, label.clone()),
                                    );
                                },
                            )),
                        )
                }),
        )
}
