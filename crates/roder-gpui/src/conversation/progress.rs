//! Keep the source transcript immutable. Only rows in this projection take
//! up space in the virtual list, even for a turn with thousands of updates.
pub(crate) mod fold;
use crate::{
    icons::{Icon, Tip},
    theme::ChromeColors,
    typography,
    workspace::Workspace,
};
use gpui::{prelude::*, *};
use roder_tui::{NativeMessage, NativePrompt};
use std::{collections::HashSet, sync::Arc, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    Message(usize),
    Progress {
        prompt: usize,
        reply: usize,
        open: bool,
    },
}

impl Row {
    pub(crate) fn source(self) -> usize {
        match self {
            Self::Message(i) => i,
            Self::Progress { prompt, .. } => prompt,
        }
    }
}

fn is_progress(m: &NativeMessage) -> bool {
    // Image results are part of the output. Errors and additional user
    // messages must never disappear when a later reply completes.
    m.images.is_empty()
        && matches!(
            m.role,
            "Roder" | "Tool" | "Agent" | "Plan" | "Shell" | "Output" | "System"
        )
}

// A text delta or updated tool output does not change which rows exist.
// Retain the index and the turn rail when the fold boundaries are unchanged.
pub(crate) fn same_layout(old: &[Arc<NativeMessage>], new: &[Arc<NativeMessage>]) -> bool {
    old.len() == new.len()
        && old.iter().zip(new).all(|(a, b)| {
            Arc::ptr_eq(a, b)
                || (a.role == b.role
                    && a.prompt == b.prompt
                    && a.completed_reply == b.completed_reply
                    && a.images.is_empty() == b.images.is_empty())
        })
}

pub(crate) fn project(
    messages: &[Arc<NativeMessage>],
    previous: &[Row],
    prepended: usize,
    toggle: Option<usize>,
) -> Arc<[Row]> {
    let expanded: HashSet<_> = previous
        .iter()
        .filter_map(|row| match row {
            Row::Progress {
                reply, open: true, ..
            } => Some(reply + prepended),
            _ => None,
        })
        .collect();
    let mut rows = Vec::with_capacity(messages.len());
    let mut input: Option<(usize, &NativePrompt)> = None;
    let mut start = 0;
    for (i, message) in messages.iter().enumerate() {
        if let Some(origin) = &message.prompt {
            let continuation = match origin {
                NativePrompt::Steer => true,
                NativePrompt::Saved(_) => input.is_some_and(|(_, first)| first == origin),
                NativePrompt::Submitted => false,
            };
            if !continuation {
                input = Some((i, origin));
            }
        }
        if message.role == "Turn" {
            input = None;
            rows.extend((start..i).map(Row::Message));
            start = i + 1;
        }
        if message.role == "Error" {
            input = None;
        }
        let Some(done) = &message.completed_reply else {
            continue;
        };
        let Some((prompt, origin)) = input.take() else {
            continue;
        };
        if let Some(turn) = &done.saved_turn
            && !matches!(origin, NativePrompt::Saved(id) if id == turn)
        {
            continue;
        }
        // A live turn can report a tool status between the answer and
        // the completion marker. Keep those notices inside the disclosure.
        let mut end = i + 1;
        if done.saved_turn.is_none() {
            while messages
                .get(end)
                .is_some_and(|m| is_progress(m) && m.role != "Roder")
            {
                end += 1;
            }
            if messages.get(end).is_none_or(|m| m.role != "Turn") {
                end = i + 1;
            }
        }
        let work = prompt + 1..end;
        let hidden = |j: usize| j != i && is_progress(&messages[j]);
        if !work.clone().any(hidden) {
            continue;
        }
        let open = expanded.contains(&i) ^ (toggle == Some(i));
        rows.extend((start..=prompt).map(Row::Message));
        rows.push(Row::Progress {
            prompt,
            reply: i,
            open,
        });
        rows.extend(work.filter(|&j| open || !hidden(j)).map(Row::Message));
        start = end;
    }
    rows.extend((start..messages.len()).map(Row::Message));
    rows.into()
}

fn worked_for(duration: Duration) -> String {
    let seconds = duration.as_secs();
    match seconds {
        0 => "Worked for <1s".into(),
        1..60 => format!("Worked for {seconds}s"),
        60..3600 => format!("Worked for {}m {}s", seconds / 60, seconds % 60),
        _ => format!("Worked for {}h {}m", seconds / 3600, seconds / 60 % 60),
    }
}

pub(super) const HEADER_HEIGHT: f32 = 32.;

pub(super) fn button(
    reply: usize,
    elapsed: Option<Duration>,
    open: bool,
    colors: ChromeColors,
    app: &Workspace,
    cx: &mut Context<Workspace>,
) -> Div {
    let action = if open {
        "Hide progress"
    } else {
        "Show all progress"
    };
    let text = elapsed.map(worked_for).unwrap_or_else(|| action.into());
    let chevron = if open {
        Icon::Chevron
    } else {
        Icon::ChevronRight
    };
    super::transcript_row(
        app.transcript_button(("turn-progress", reply), action.into(), colors)
            .aria_description(text.clone())
            .aria_expanded(open)
            // Keep keyboard scrolling available if a pointer-opened
            // disclosure is recycled outside the viewport.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .tooltip(move |_, cx| cx.new(|_| Tip(action.into(), colors)).into())
            .ml(px(6.))
            .px(px(5.))
            .h(px(HEADER_HEIGHT - 6.))
            .gap(px(4.))
            .text_size(px(typography::PRIMARY))
            .text_color(colors.muted)
            .child(text)
            .child(chevron.draw(colors.muted).size(px(14.)))
            .on_click(cx.listener(move |app, _, _, cx| app.toggle_progress(reply, cx))),
        false,
    )
    .py(px(3.))
}

#[cfg(test)]
mod tests {
    use super::{
        Arc, Duration, NativeMessage, NativePrompt, Row, project, same_layout, worked_for,
    };
    use Row::{Message, Progress};
    use roder_tui::NativeCompletedReply;

    fn message(role: &'static str) -> Arc<NativeMessage> {
        Arc::new(NativeMessage {
            role,
            prompt: (role == "You").then_some(NativePrompt::Submitted),
            completed_reply: None,
            text: role.into(),
            color: ratatui::style::Color::Reset,
            detail: None,
            tools: vec![],
            images: vec![],
        })
    }

    fn answer(turn: Option<&str>) -> Arc<NativeMessage> {
        let mut reply = message("Roder");
        Arc::get_mut(&mut reply).unwrap().completed_reply = Some(NativeCompletedReply {
            saved_turn: turn.map(Arc::from),
            elapsed: None,
        });
        reply
    }

    fn saved_input(turn: &str) -> Arc<NativeMessage> {
        let mut input = message("You");
        Arc::get_mut(&mut input).unwrap().prompt = Some(NativePrompt::Saved(turn.into()));
        input
    }

    #[test]
    fn only_successful_work_folds_and_direct_answers_have_no_button() {
        let mut messages = vec![
            message("You"),
            message("Roder"),
            message("Tool"),
            message("Roder"),
        ];
        let live = project(&messages, &[], 0, None);
        assert_eq!(&*live, &[Message(0), Message(1), Message(2), Message(3)]);
        let mut completed = messages.clone();
        completed[3] = answer(None);
        assert!(!same_layout(&messages, &completed));
        completed.extend([
            message("System"),
            message("Turn"),
            message("You"),
            answer(None),
            message("Turn"),
        ]);
        let folded = project(&completed, &live, 0, None);
        assert_eq!(
            &*folded,
            &[
                Message(0),
                Progress {
                    prompt: 0,
                    reply: 3,
                    open: false
                },
                Message(3),
                Message(6),
                Message(7)
            ]
        );
        let open = project(&completed, &folded, 0, Some(3));
        assert_eq!(
            &open[2..6],
            &[Message(1), Message(2), Message(3), Message(4)]
        );
        assert_eq!(project(&completed, &open, 0, Some(3)), folded);
        messages.push(message("Error"));
        messages.extend([message("You"), answer(None)]);
        assert_eq!(project(&messages, &live, 0, None).len(), messages.len());
    }

    #[test]
    fn restored_steers_images_and_expansion_survive_history_paging() {
        let mut image = message("Tool");
        Arc::get_mut(&mut image)
            .unwrap()
            .images
            .push("result.png".into());
        let mut rows = vec![
            saved_input("a"),
            message("Roder"),
            saved_input("a"),
            message("Agent"),
            image,
            answer(Some("a")),
        ];
        let compact = project(&rows, &[], 0, None);
        assert_eq!(
            &*compact,
            &[
                Message(0),
                Progress {
                    prompt: 0,
                    reply: 5,
                    open: false
                },
                Message(2),
                Message(4),
                Message(5)
            ]
        );
        let open = project(&rows, &compact, 0, Some(5));
        rows.splice(
            0..0,
            [
                saved_input("earlier"),
                message("Tool"),
                answer(Some("earlier")),
            ],
        );
        let paged = project(&rows, &open, 3, None);
        assert_eq!(
            paged[1],
            Progress {
                prompt: 0,
                reply: 2,
                open: false
            }
        );
        assert_eq!(
            paged[4],
            Progress {
                prompt: 3,
                reply: 8,
                open: true
            }
        );
        assert_eq!(paged.last(), Some(&Message(8)));
    }

    #[test]
    fn partial_pages_never_fold_the_previous_turn_with_an_unrelated_answer() {
        let messages = [
            saved_input("interrupted"),
            message("Tool"),
            answer(Some("other")),
        ];
        assert_eq!(
            &*project(&messages, &[], 0, None),
            &[Message(0), Message(1), Message(2)]
        );
        assert_eq!(worked_for(Duration::from_secs(615)), "Worked for 10m 15s");
    }
}
