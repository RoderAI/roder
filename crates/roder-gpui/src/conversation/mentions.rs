use super::{NativeInput, NativeViewState, Workspace};
use crate::icons::{Icon, Tip};
use crate::theme::ChromeColors;
use crate::typography;
use gpui::{prelude::*, *};
use std::sync::Arc;

const ROW: f32 = 54.;

#[derive(Default)]
struct Menu {
    scroll: UniformListScrollHandle,
    last: Option<(String, (usize, usize), usize)>,
}

/// Float above the input so filtering or scrolling never moves the transcript.
pub(super) fn popup(
    frame: Arc<NativeViewState>,
    colors: ChromeColors,
    viewport: &super::Viewport<'_>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> impl IntoElement + use<> {
    let count = frame.mentions.len();
    let background = if frame.custom_theme() {
        colors.panel
    } else {
        colors.selected
    };
    let height = (viewport.height * 0.36)
        .clamp(px(ROW), px(5. * ROW))
        .min(px(count as f32 * ROW));
    let menu = window.use_state(cx, |_, _| Menu::default());
    let scroll = menu.update(cx, |menu, _| {
        // Leave wheel scrolling alone on unrelated redraws, including streaming.
        let current = (
            frame.thread_id.clone(),
            frame.cursor,
            frame.selected_suggestion,
        );
        if menu.last.as_ref() != Some(&current) {
            menu.scroll
                .scroll_to_item(frame.selected_suggestion, ScrollStrategy::Nearest);
            menu.last = Some(current);
        }
        menu.scroll.clone()
    });
    let list = uniform_list(
        "mention-results",
        count,
        cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
            range.map(|i| row(&frame, i, colors, cx)).collect()
        }),
    )
    .track_scroll(&scroll)
    .h(height)
    .w_full();
    let tab = viewport.tab;
    let panel = div()
        .id("composer-mentions")
        .role(Role::ListBox)
        .aria_label("Composer suggestions")
        .absolute()
        .bottom(relative(1.))
        .mb(px(8.))
        .left_0()
        .right_0()
        .occlude()
        .overflow_hidden()
        .rounded(px(20.))
        .shadow_lg()
        .border_1()
        .border_color(colors.border)
        .bg(background)
        .p(px(6.))
        .on_mouse_down_out(
            cx.listener(move |app, _, _, _| app.send_to(tab, NativeInput::ClosePicker)),
        )
        .child(list)
        .child(super::scrollbar(scroll, height, colors.muted));
    crate::motion::fade_in(panel, "mentions-enter")
}

fn row(
    frame: &NativeViewState,
    index: usize,
    colors: ChromeColors,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    let (insert, label) = &frame.mentions[index];
    let (title, detail) = label.split_once('\n').unwrap_or((label, ""));
    let icon = if insert.starts_with('$') {
        Icon::Skill
    } else if detail.starts_with("File · ") {
        Icon::File
    } else {
        Icon::Mention
    };
    let selected = frame.selected_suggestion == index;
    let insert = insert.clone();
    let tip = label.clone();
    div()
        .id(("mention", index))
        .role(Role::ListBoxOption)
        .aria_label(title.to_owned())
        .aria_description(detail.to_owned())
        .aria_selected(selected)
        .h(px(ROW))
        .w_full()
        .flex()
        .items_center()
        .gap_3()
        .px_3()
        .rounded(px(14.))
        .cursor_pointer()
        .text_color(colors.ink)
        .when(selected, |d| d.bg(colors.ink.opacity(0.085)))
        .when(!selected, |d| d.hover(|d| d.bg(colors.ink.opacity(0.05))))
        .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone(), colors)).into())
        .on_click(cx.listener(move |app, _, _, _| app.send(NativeInput::Mention(insert.clone()))))
        .child(icon.draw(colors.ink).size(px(17.)))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .truncate()
                        .text_size(px(typography::PRIMARY))
                        .line_height(px(typography::PRIMARY_LINE))
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .child(title.to_owned()),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(typography::UI))
                        .line_height(px(17.))
                        .text_color(colors.muted)
                        .child(detail.to_owned()),
                ),
        )
}
