//! Native transcript disclosures for individual calls and contiguous tool activity.
mod chrome;
mod details;
mod patch;
mod summary;
use crate::icons::{Icon, Tip};
use crate::typography;
use crate::{
    theme::{self, ChromeColors},
    workspace::Workspace,
};
use gpui::{prelude::*, *};
use roder_tui::{NativeInput, NativeMessage, NativeToolCall, NativeViewState, ToolTimelineStatus};

pub fn activity(
    row: usize,
    frame: &NativeViewState,
    app: &crate::workspace::RowContext<'_>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let colors = ChromeColors::new(Some(frame));
    let message = &frame.messages[row];
    let calls = &message.tools;
    let mut body = div()
        .w_full()
        .px_3()
        .py(px(4.))
        .min_w_0()
        .flex()
        .flex_col()
        .text_size(px(typography::PRIMARY));
    if calls[0].is_chrome() {
        body = body.child(chrome::card(message, colors, app.local_chat_id(), cx));
    }
    if calls.len() == 1 {
        return body.child(call_row(&calls[0], row, message, colors, app, window, cx));
    }
    let key = format!("group/{}", calls[0].id);
    let open = app.disclosure(&key);
    body = body.child(trigger(
        key,
        summary::group(calls),
        open,
        row,
        calls,
        colors,
        cx,
    ));
    if open {
        body = body.child(
            div()
                .id(("activity-list", row))
                .max_h(px(300.))
                .overflow_y_scroll()
                .pl_4()
                .border_l_1()
                .border_color(colors.border)
                .children(
                    calls
                        .iter()
                        .map(|call| call_row(call, row, message, colors, app, window, cx)),
                ),
        );
    }
    body
}

fn call_row(
    call: &NativeToolCall,
    row: usize,
    message: &std::sync::Arc<NativeMessage>,
    colors: ChromeColors,
    app: &crate::workspace::RowContext<'_>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let images: &[_] = if message.tools.len() > 1 {
        &[]
    } else {
        &message.images
    };
    let nested = message.tools.len() > 1;
    let key = format!("call/{}", call.id);
    let open = app.disclosure(&key);
    let header = trigger(
        key,
        summary::single(call, nested),
        open,
        row,
        std::slice::from_ref(call),
        colors,
        cx,
    );
    let mut body = div().w_full().min_w_0().child(header);
    if let Some(patch) = &call.live_patch {
        return body.when(open, |body| body.child(patch::ticker(patch, colors)));
    }
    if open {
        let mut detail = div()
            .id(SharedString::from(format!("output/{}", call.id)))
            .ml_2()
            .pl_4()
            .py_1()
            .border_l_1()
            .border_color(colors.border)
            .max_h(px(240.))
            .overflow_y_scroll()
            .font_family(crate::markdown::MONO)
            .text_size(px(typography::CODE))
            .line_height(px(typography::CODE_LINE))
            .text_color(colors.muted);
        if !nested && call.integration_name().is_some() {
            detail = detail.child(
                div()
                    .text_color(colors.ink)
                    .child(summary::single(call, true)),
            );
        }
        if !call.diff.is_empty() {
            detail = detail.child(patch::view(call, message, row, colors, app, window, cx));
        }
        detail = detail.child(details::render(call, images, row, colors, app, window, cx));
        if call.shell {
            let id = call.id.clone();
            detail =
                detail.child(
                    div()
                        .id(SharedString::from(format!("inspect/{id}")))
                        .role(Role::Button)
                        .aria_label("Inspect command")
                        .cursor_pointer()
                        .child("Inspect command ↗")
                        .on_click(cx.listener(move |app, _, _, _| {
                            app.send(NativeInput::OpenTool(id.clone()))
                        })),
                );
        } else if call.input.is_empty()
            && call.output.is_empty()
            && images.is_empty()
            && call.diff.is_empty()
        {
            detail = detail.child("No output");
        }
        body = body.child(detail);
    }
    body
}

fn trigger(
    key: String,
    label: String,
    open: bool,
    row: usize,
    calls: &[NativeToolCall],
    colors: ChromeColors,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    use ToolTimelineStatus::*;
    let mut failures = calls.iter().filter(|c| c.status == Failed);
    let status = if let Some(first) = failures.next() {
        let text = if calls.len() == 1 {
            "Failed".into()
        } else {
            format!("{} failed", 1 + failures.count())
        };
        Some((text, rgb(theme::color(first.color, 0xd96c78))))
    } else if calls.len() == 1 && calls[0].status == Running {
        Some(("Running".to_owned(), colors.muted))
    } else {
        None
    };
    let totals = calls
        .iter()
        .filter_map(|c| c.live_patch.as_ref())
        .map(|p| (p.additions, p.removals))
        .reduce(|(a, b), (c, d)| (a + c, b + d));
    let mut full = match &status {
        Some((state, _)) => format!("{label} {state}"),
        None => label.clone(),
    };
    if let Some((added, removed)) = totals {
        full.push_str(&format!(", {added} added, {removed} removed"));
    }
    div()
        .id(SharedString::from(key.clone()))
        .role(Role::Button)
        .aria_label(full.clone())
        .aria_expanded(open)
        .tooltip(move |_, cx| cx.new(|_| Tip(full.clone(), colors)).into())
        .w_full()
        .min_w_0()
        .h(px(24.))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(typography::PRIMARY))
        .text_color(colors.muted)
        .cursor_pointer()
        .rounded_md()
        .hover(|s| s.bg(colors.selected.opacity(0.4)).text_color(colors.ink))
        .child(
            if open { Icon::Chevron } else { Icon::Tool }
                .draw(colors.muted)
                .size(px(15.)),
        )
        .child(div().min_w_0().truncate().child(label))
        .when_some(totals, |d, (added, removed)| {
            d.child(patch::counts(added, removed, colors))
        })
        .when_some(status, |d, (state, ink)| {
            d.child(
                div()
                    .flex_none()
                    .text_size(px(typography::SMALL))
                    .text_color(ink)
                    .child(state),
            )
        })
        .on_click(cx.listener(move |app, _, _, cx| app.set_disclosure(key.clone(), !open, row, cx)))
}
