//! Native transcript disclosures for individual calls and contiguous tool activity.
mod details;
use crate::{
    theme::{self, ChromeColors},
    workspace::Workspace,
};
use gpui::{prelude::*, *};
use roder_tui::{NativeInput, NativeToolCall, NativeViewState, ToolTimelineStatus};

pub fn activity(
    calls: &[NativeToolCall],
    row: usize,
    frame: &NativeViewState,
    app: &Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let colors = ChromeColors::new(Some(frame));
    let mut body = div()
        .px_3()
        .py_1()
        .min_w_0()
        .flex()
        .flex_col()
        .text_size(px(14.));
    if calls.len() == 1 {
        return body.child(call_row(
            &calls[0],
            row,
            &frame.messages[row].images,
            colors,
            app,
            window,
            cx,
        ));
    }
    let running = calls
        .iter()
        .any(|c| c.status == ToolTimelineStatus::Running);
    let failed = calls
        .iter()
        .filter(|c| c.status == ToolTimelineStatus::Failed)
        .count();
    let mut summary = if running {
        format!("Running tools · {} calls", calls.len())
    } else {
        activity_label(calls)
    };
    if failed > 0 {
        summary.push_str(&format!(" · {failed} failed"));
    }
    let key = format!("group/{}", calls[0].id);
    let open = app.disclosure(&key, false);
    let color = calls
        .iter()
        .find(|c| c.status == ToolTimelineStatus::Failed)
        .map_or(colors.muted, |c| rgb(theme::color(c.color, 0xd96c78)));
    body = body.child(
        trigger(key, summary.clone(), open, row, colors, cx)
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(color)
                    .child(summary),
            )
            .child(arrow(open, colors)),
    );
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
                        .map(|call| call_row(call, row, &[], colors, app, window, cx)),
                ),
        );
    }
    body
}

fn activity_label(calls: &[NativeToolCall]) -> String {
    let total = calls.len();
    let read = calls.iter().filter(|c| c.title == "Read").count();
    let skills = calls.iter().filter(|c| c.title == "Read skill").count();
    let searches = calls.iter().filter(|c| c.title == "Search").count();
    let commands = calls
        .iter()
        .filter(|c| c.shell && !matches!(c.title.as_str(), "Read" | "Read skill" | "Search"))
        .count();
    if read == total {
        return format!("Read {total} files");
    }
    if skills == total {
        return format!("Read {total} skills");
    }
    if searches == total {
        return format!("Searched {total} patterns");
    }
    if commands == total {
        return format!("Ran {total} commands");
    }
    let mut parts = Vec::new();
    for (n, one, many) in [
        (read, "file", "files"),
        (skills, "skill", "skills"),
        (searches, "search", "searches"),
        (commands, "command", "commands"),
        (total - read - skills - searches - commands, "tool", "tools"),
    ] {
        if n > 0 {
            parts.push(format!("{n} {}", if n == 1 { one } else { many }));
        }
    }
    if parts.len() == 1 {
        format!("Used {}", parts[0])
    } else {
        format!("Explored {}", parts.join(", "))
    }
}

fn call_row(
    call: &NativeToolCall,
    row: usize,
    images: &[std::path::PathBuf],
    colors: ChromeColors,
    app: &Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let key = format!("call/{}", call.id);
    let open = app.disclosure(&key, false);
    let (mark, status) = match call.status {
        ToolTimelineStatus::Running => ("↻", "Running"),
        ToolTimelineStatus::Failed => ("×", "Failed"),
        ToolTimelineStatus::Completed => ("", ""),
    };
    let title = match (call.title.as_str(), call.status) {
        ("Read", ToolTimelineStatus::Running) => "Reading",
        ("Read skill", ToolTimelineStatus::Running) => "Reading skill",
        ("Search", ToolTimelineStatus::Running) => "Searching",
        ("Run", ToolTimelineStatus::Running) => "Running",
        ("List files", ToolTimelineStatus::Running) => "Listing files",
        ("Search", ToolTimelineStatus::Completed) => "Searched",
        ("List files", ToolTimelineStatus::Completed) => "Listed files",
        ("Run", ToolTimelineStatus::Completed) => "Ran",
        _ => call.title.as_str(),
    };
    let accessible = [title, &call.subject, status]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let color = rgb(theme::color(call.color, 0xb3bac5));
    let header = trigger(key, accessible, open, row, colors, cx)
        .when(!mark.is_empty(), |d| {
            d.child(div().text_color(color).child(mark))
        })
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .child(title.to_owned()),
        )
        .when(!call.subject.is_empty(), |d| {
            d.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(colors.muted)
                    .child(call.subject.clone()),
            )
        })
        .child(arrow(open, colors))
        .when(!status.is_empty(), |d| {
            d.child(div().text_size(px(12.)).text_color(color).child(status))
        });
    let mut body = div().w_full().min_w_0().child(header);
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
            .text_size(px(12.))
            .text_color(colors.muted);
        for (i, (text, ink)) in call.diff.iter().enumerate() {
            detail = detail.child(
                div()
                    .id(("diff-line", i))
                    .role(Role::Label)
                    .aria_label(text.clone())
                    .text_color(rgb(theme::color(*ink, 0xb3bac5)))
                    .child(text.clone()),
            );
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

fn arrow(open: bool, colors: ChromeColors) -> Div {
    div()
        .flex_none()
        .text_color(colors.muted)
        .child(if open { "⌄" } else { "›" })
}

fn trigger(
    key: String,
    label: String,
    open: bool,
    row: usize,
    colors: ChromeColors,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    div()
        .id(SharedString::from(key.clone()))
        .role(Role::Button)
        .aria_label(label)
        .aria_expanded(open)
        .w_full()
        .min_w_0()
        .min_h(px(24.))
        .flex()
        .items_center()
        .gap_2()
        .cursor_pointer()
        .rounded_sm()
        .hover(|s| s.bg(colors.selected.opacity(0.35)))
        .on_click(cx.listener(move |app, _, _, cx| app.set_disclosure(key.clone(), !open, row, cx)))
}
