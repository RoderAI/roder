use crate::{theme::ChromeColors, workspace::Workspace};
use gpui::{prelude::*, *};
use roder_tui::{NativeViewState, ToolTimelineStatus};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Change {
    written: bool,
    added: usize,
    removed: usize,
}

// Only accept canonical GitHub pull links, never arbitrary URLs from tool output.
fn pull_links(output: &str) -> impl Iterator<Item = (String, String)> + '_ {
    output
        .split("https://github.com/")
        .skip(1)
        .filter_map(|tail| {
            let mut parts = tail.split('/');
            let owner = parts.next()?;
            let repo = parts.next()?;
            if parts.next()? != "pull"
                || [owner, repo].iter().any(|s| {
                    s.is_empty()
                        || matches!(*s, "." | "..")
                        || !s
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                })
            {
                return None;
            }
            let number = parts.next()?.split(|c: char| !c.is_ascii_digit()).next()?;
            let number = number.parse::<u64>().ok()?;
            Some((
                format!("https://github.com/{owner}/{repo}/pull/{number}"),
                format!("{owner}/{repo} #{number}"),
            ))
        })
}

fn creates_pull(name: &str, shell: bool, input: &str) -> bool {
    name.ends_with("create_pull_request")
        || (shell
            && input.split(['\n', '&', ';', '|']).any(|command| {
                command
                    .trim()
                    .trim_start_matches("$ ")
                    .split_whitespace()
                    .take(3)
                    .eq(["gh", "pr", "create"])
            }))
}

pub fn popover(frame: &NativeViewState, colors: ChromeColors, cx: &Context<Workspace>) -> Div {
    let mut files = BTreeMap::<&str, Change>::new();
    let mut pulls = BTreeMap::new();
    let mut images = BTreeSet::new();
    for message in frame.messages.iter() {
        for call in &message.tools {
            if call.status != ToolTimelineStatus::Completed {
                continue;
            }
            if creates_pull(&call.name, call.shell, &call.input) {
                pulls.extend(pull_links(&call.output));
            }
            if call.name == "media_generate_image" {
                images.extend(message.images.iter().cloned());
            }
            for change in &call.changes {
                let file = files.entry(&change.path).or_default();
                file.written |= change.written;
                file.added += change.additions;
                file.removed += change.deletions;
            }
        }
    }

    let heading = |text: &'static str| {
        div()
            .mt_2()
            .pt_2()
            .border_t_1()
            .border_color(colors.border)
            .text_color(colors.muted)
            .child(text)
    };
    let row = |id: (&'static str, usize), title: String| {
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(title)
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .hover(move |d| d.bg(colors.selected))
    };
    let mut card = div()
        .id(SharedString::from(format!("details-{}", frame.thread_id)))
        .occlude()
        .overflow_y_scroll()
        .w(px(310.))
        .max_w_full()
        .bg(colors.panel)
        .border_1()
        .border_color(colors.border)
        .rounded_xl()
        .shadow_lg()
        .p_3()
        .text_size(px(13.))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Thread details"),
        );
    if files.is_empty() && pulls.is_empty() && images.is_empty() {
        card = card.child(
            div()
                .mt_2()
                .text_color(colors.muted)
                .child("Pull requests, generated images and files will appear here."),
        );
    }
    if !pulls.is_empty() {
        card = card.child(heading("Pull requests"));
        for (i, (url, label)) in pulls.into_iter().enumerate() {
            card = card.child(
                row(("pull", i), label.clone())
                    .child(div().flex_1().truncate().child(label))
                    .child("↗")
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
    }
    if !images.is_empty() {
        card =
            card.child(heading("Generated images")).child(
                div().flex().flex_wrap().gap_2().mt_2().children(
                    images.into_iter().enumerate().map(|(i, path)| {
                        crate::images::thumbnail(("generated", i), path, 76.)
                            .w(px(82.))
                            .overflow_hidden()
                    }),
                ),
            );
    }
    for (written, title) in [(true, "Artifacts"), (false, "Changes")] {
        let mut entries = files
            .iter()
            .filter(|(_, f)| f.written == written)
            .peekable();
        if entries.peek().is_none() {
            continue;
        }
        card = card.child(heading(title));
        for (i, (&path, file)) in entries.enumerate() {
            let path = path.to_owned();
            card = card.child(
                row((title, i), format!("Copy path: {path}"))
                    .child(div().flex_1().truncate().child(path.clone()))
                    .child(
                        div()
                            .text_color(colors.muted)
                            .child(format!("+{} -{}", file.added, file.removed)),
                    )
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(path.clone()))
                    }),
            );
        }
    }
    if !files.is_empty() {
        card = card.child(
            div()
                .text_size(px(11.))
                .text_color(colors.muted)
                .child("Click a file to copy its path"),
        );
    }
    if frame.older_history {
        card = card.child(heading("Showing loaded messages only"));
    }
    div()
        .absolute()
        .inset_0()
        .top(px(48.))
        .flex()
        .justify_end()
        .items_start()
        .p_3()
        .child(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .id("dismiss-details")
                .on_click(cx.listener(|app, _, _, cx| {
                    app.details_tab = None;
                    cx.notify();
                })),
        )
        .child(card.max_h_full())
}

#[cfg(test)]
mod tests {
    use super::{BTreeMap, creates_pull, pull_links};

    #[test]
    fn pull_links_are_canonical_and_deduplicated() {
        let output = r#"{"html_url":"https://github.com/org/my.repo/pull/42"}
            https://github.com/org/my.repo/pull/42/files
            https://github.com/org/my.repo/issues/5 https://github.com/../repo/pull/5"#;
        let links: BTreeMap<_, _> = pull_links(output).collect();
        assert_eq!(links.len(), 1);
        assert_eq!(
            links["https://github.com/org/my.repo/pull/42"],
            "org/my.repo #42"
        );
    }

    #[test]
    fn pull_creation_excludes_lookups() {
        assert!(creates_pull(
            "shell",
            true,
            "$ cd app && gh pr create --fill"
        ));
        assert!(creates_pull("github__create_pull_request", false, "{}"));
        assert!(!creates_pull("shell", true, "$ gh pr list"));
        assert!(!creates_pull("shell", true, "$ echo gh pr create"));
        assert!(!creates_pull("read_file", false, "gh pr create"));
    }
}
