use super::{TimelineItemKind, TimelineState};
use crate::app::NativeMessage;
impl TimelineState {
    pub(in crate::app) fn native_messages(&self, theme: crate::app::Theme) -> Vec<NativeMessage> {
        use TimelineItemKind::*;
        self.items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                let (role, text, detail) = match &item.kind {
                    User(t, _) => ("You", t.clone(), None),
                    Assistant(m) => ("Roder", m.text.clone(), None),
                    Reasoning(_) if theme.hide_thinking => return None,
                    Reasoning(m) => ("Reasoning", m.text.clone(), None),
                    Error(t) => ("Error", t.clone(), None),
                    Shell(t) => ("Shell", t.clone(), None),
                    ShellOutput(t) => ("Output", t.clone(), None),
                    System(t) => ("System", t.clone(), None),
                    Tool(t) => (
                        "Tool",
                        format!("{} · {:?}", t.entry.label(), t.status),
                        Some(format!(
                            "{}\n\n{}",
                            t.entry.arguments,
                            t.output.as_deref().unwrap_or_default()
                        )),
                    ),
                    TurnCompleted(t) => (
                        "Turn",
                        format!(
                            "Completed in {:.1}s · {} input · {} output tokens",
                            t.elapsed.as_secs_f32(),
                            t.input_tokens,
                            t.output_tokens
                        ),
                        None,
                    ),
                    SubagentTrace(t) => {
                        ("Agent", t.summary.title.clone(), Some(t.items.join("\n")))
                    }
                    PlanReview(t) => (
                        "Plan",
                        format!("{} · {:?}", t.review.title, t.review.status),
                        Some(
                            t.review
                                .steps
                                .iter()
                                .map(|step| {
                                    format!(
                                        "{} {}",
                                        if step.completed { "✓" } else { "○" },
                                        step.title
                                    )
                                })
                                .chain(std::iter::once(t.review.markdown.clone()))
                                .chain(t.review.comments.iter().map(|c| c.body.clone()))
                                .collect::<Vec<_>>()
                                .join("\n"),
                        ),
                    ),
                };
                let images = match &item.kind {
                    User(_, paths) => paths.clone(),
                    Tool(t) if matches!(t.status, super::ToolTimelineStatus::Completed) => {
                        super::tool_image_paths(
                            &self.image_origin,
                            &t.entry.name,
                            &t.entry.arguments,
                            t.output.as_deref(),
                        )
                    }
                    _ => self.image_previews.paths(index),
                };
                Some(NativeMessage {
                    tool_id: match &item.kind {
                        Tool(t) => Some(t.tool_id.clone()),
                        _ => None,
                    },
                    color: match &item.kind {
                        Error(_) => theme.error,
                        Shell(_) | ShellOutput(_) => theme.shell,
                        Reasoning(_) => theme.thinking,
                        Tool(t) if matches!(t.status, super::ToolTimelineStatus::Running) => {
                            theme.tool_running
                        }
                        Tool(_) => theme.tool,
                        TurnCompleted(_) | System(_) => theme.muted,
                        _ => theme.text,
                    },
                    role,
                    text,
                    detail,
                    images,
                })
            })
            .collect()
    }
}
