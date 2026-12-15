mod blocks;
mod tools;

use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use time::OffsetDateTime;

use super::super::Theme;
use super::super::stream_animation::{
    AnimatedText, StreamFadePalette, animated_markdown_lines, animated_plain_lines,
};
use super::super::transcript_hyperlinks::LinkTargets;
use super::args::RELATIVE_TIME_COLUMN_WIDTH;
use super::is_shell_like_tool;
use super::markdown::markdown_with_links;
use super::patch_preview::{tool_diff_preview, tool_diff_preview_lines};
use super::preview::agent_swarm_result_summary;
use super::{
    MESSAGE_FOLD_LINE_LIMIT, RUNNING_SHELL_TAIL_ROWS, TimelineItem, TimelineItemKind,
    ToolTimelineStatus, ToolTimelineTool, reasoning_visible_body,
};

use blocks::*;
#[cfg(test)]
pub(super) use tools::terminal_output_spans;

impl TimelineItem {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render(
        &self,
        selected: bool,
        expanded: bool,
        theme: Theme,
        width: u16,
        animation_frame: u64,
        message_folding: bool,
        now: OffsetDateTime,
        lines: &mut Vec<Line<'static>>,
        link_targets: &mut LinkTargets,
    ) {
        match &self.kind {
            TimelineItemKind::User(text, ..) => {
                let folded = fold_message_body(text, expanded || !message_folding);
                push_user_block_lines(lines, &folded.body, selected, theme, width);
                push_fold_notice(lines, folded.hidden_lines, theme, message_folding);
            }
            TimelineItemKind::Assistant(message) => {
                let rendered = message.animator.rendered_text();
                let body = if rendered.is_animating() {
                    rendered.as_str()
                } else {
                    &message.text
                };
                let body_style = assistant_body_style(message.phase.as_deref(), theme);
                let fade_palette = assistant_fade_palette(message.phase.as_deref());
                let folded = fold_message_body(body, expanded || !message_folding);
                let content_width = timeline_block_content_width(width);
                if rendered.is_animating() {
                    let animated = message.animator.rendered_text();
                    let animated = if folded.body.len() == animated.as_str().len() {
                        animated
                    } else {
                        AnimatedText::from_visible(folded.body.clone())
                    };
                    push_rendered_body_lines(
                        lines,
                        "",
                        animated_markdown_lines(
                            &animated,
                            item_style(body_style, selected, theme),
                            theme,
                            fade_palette,
                            |body, style, theme| {
                                markdown_with_links(body, style, theme, content_width, link_targets)
                            },
                        ),
                        theme.subtle(),
                    );
                } else {
                    push_rendered_body_lines(
                        lines,
                        "",
                        markdown_with_links(
                            &folded.body,
                            item_style(body_style, selected, theme),
                            theme,
                            content_width,
                            link_targets,
                        ),
                        theme.subtle(),
                    );
                }
                push_fold_notice(lines, folded.hidden_lines, theme, message_folding);
            }
            TimelineItemKind::Reasoning(message) => {
                let rendered = message.animator.rendered_text();
                let text = if rendered.is_animating() {
                    rendered.as_str()
                } else {
                    &message.text
                };
                let body = reasoning_visible_body(text);
                if !body.trim().is_empty() {
                    let folded = fold_message_body(&body, expanded || !message_folding);
                    let max_text_width = timeline_block_content_width(width).saturating_sub(3);
                    let wrapped_body = wrap_text(&folded.body, max_text_width).join("\n");
                    let body_style = item_style(
                        theme.thinking().add_modifier(Modifier::ITALIC),
                        selected,
                        theme,
                    );
                    if rendered.is_animating() {
                        let vis_body = reasoning_visible_body(rendered.as_str());
                        let folded_vis_body =
                            fold_message_body(&vis_body, expanded || !message_folding);
                        let wrapped_vis_body =
                            wrap_text(&folded_vis_body.body, max_text_width).join("\n");

                        let full_body = reasoning_visible_body(&message.text);
                        let folded_full_body =
                            fold_message_body(&full_body, expanded || !message_folding);
                        let wrapped_full_body =
                            wrap_text(&folded_full_body.body, max_text_width).join("\n");

                        let pending_body = if wrapped_full_body.starts_with(&wrapped_vis_body) {
                            wrapped_full_body[wrapped_vis_body.len()..].to_string()
                        } else {
                            String::new()
                        };

                        let animated = AnimatedText::new(
                            wrapped_vis_body,
                            pending_body,
                            rendered.gradient_len,
                        );
                        push_reasoning_rendered_lines(
                            lines,
                            animated_plain_lines(
                                &animated,
                                body_style,
                                theme,
                                StreamFadePalette::Neutral,
                            ),
                            selected,
                            theme,
                            width,
                        );
                    } else {
                        push_reasoning_body_lines(
                            lines,
                            &wrapped_body,
                            body_style,
                            selected,
                            theme,
                            width,
                        );
                    }
                    push_fold_notice(lines, folded.hidden_lines, theme, message_folding);
                }
            }
            TimelineItemKind::Compaction { text, .. } => {
                let label = format!("  ── {} ──", text.lines().next().unwrap_or_default());
                lines.push(Line::from(Span::styled(
                    truncate_end(&label, usize::from(width)),
                    theme.muted(),
                )));
            }
            TimelineItemKind::System(text) | TimelineItemKind::TerminalNotice(text) => {
                let folded = fold_message_body(text, expanded || !message_folding);
                if !push_entrypoint_hint_lines(lines, &folded.body, selected, theme, width) {
                    push_body_lines(
                        lines,
                        "    ",
                        &folded.body,
                        theme.subtle(),
                        item_style(theme.muted(), selected, theme),
                    );
                }
                push_fold_notice(lines, folded.hidden_lines, theme, message_folding);
            }
            TimelineItemKind::TurnCompleted(summary) => {
                let reasoning = summary
                    .reasoning_tokens
                    .filter(|tokens| *tokens > 0)
                    .map(|tokens| format!("  thinking {}", format_compact_count(u64::from(tokens))))
                    .unwrap_or_default();
                let text = format!(
                    "  Turn completed in {}.  ↑ {}  ↓ {}{}  thread {} tokens",
                    format_duration(summary.elapsed),
                    format_compact_count(u64::from(summary.input_tokens)),
                    format_compact_count(u64::from(summary.output_tokens)),
                    reasoning,
                    format_compact_count(summary.thread_tokens),
                );
                lines.push(Line::from(Span::styled(
                    pad_to_width(&text, width),
                    item_style(theme.muted(), selected, theme),
                )));
            }
            TimelineItemKind::Error(text) => {
                let folded = fold_message_body(text, expanded || !message_folding);
                push_body_lines(
                    lines,
                    "! ",
                    &folded.body,
                    theme.error(),
                    item_style(theme.error(), selected, theme),
                );
                push_fold_notice(lines, folded.hidden_lines, theme, message_folding);
            }
            TimelineItemKind::Shell(command) => push_body_lines(
                lines,
                "$ ",
                &format!("!{command}"),
                theme.shell(),
                item_style(theme.text(), selected, theme),
            ),
            TimelineItemKind::ShellOutput(output) => {
                let folded = fold_message_body(output, expanded || !message_folding);
                push_body_lines(
                    lines,
                    "↳ ",
                    &folded.body,
                    theme.subtle(),
                    item_style(theme.muted(), selected, theme),
                );
                push_fold_notice(lines, folded.hidden_lines, theme, message_folding);
            }
            TimelineItemKind::Tool(tool) => {
                tool.render(
                    selected,
                    expanded,
                    theme,
                    width,
                    animation_frame,
                    now,
                    lines,
                );
            }
            TimelineItemKind::SubagentTrace(trace) => {
                trace.render(selected, expanded, theme, animation_frame, lines);
            }
            TimelineItemKind::PlanReview(review) => {
                review.render(selected, expanded, theme, lines);
            }
        }
    }
}

fn tail_lines(output: &str, limit: usize) -> Vec<&str> {
    let lines = output.lines().collect::<Vec<_>>();
    let start = lines.len().saturating_sub(limit);
    lines[start..].to_vec()
}

struct FoldedBody {
    body: String,
    hidden_lines: usize,
}

fn fold_message_body(body: &str, expanded: bool) -> FoldedBody {
    let lines = body.lines().collect::<Vec<_>>();
    if expanded || lines.len() <= MESSAGE_FOLD_LINE_LIMIT {
        return FoldedBody {
            body: body.to_string(),
            hidden_lines: 0,
        };
    }

    FoldedBody {
        body: lines[..MESSAGE_FOLD_LINE_LIMIT].join("\n"),
        hidden_lines: lines.len() - MESSAGE_FOLD_LINE_LIMIT,
    }
}

fn push_fold_notice(
    lines: &mut Vec<Line<'static>>,
    hidden_lines: usize,
    theme: Theme,
    enabled: bool,
) {
    if hidden_lines == 0 || !enabled {
        return;
    }
    let label = if hidden_lines == 1 {
        "  … 1 more line".to_string()
    } else {
        format!("  … {hidden_lines} more lines")
    };
    lines.push(Line::from(Span::styled(
        label,
        theme.muted().add_modifier(Modifier::ITALIC),
    )));
}

pub(super) fn work_line(
    summary: &super::layout::WorkSummary,
    selected: bool,
    theme: Theme,
    width: u16,
) -> Line<'static> {
    let marker = if summary.expanded { "▾" } else { "▸" };
    let mut label = format!("  {marker} Worked");
    if let Some(duration) = summary.elapsed {
        label.push_str(&format!(" for {}", format_duration(duration)));
    }
    for (count, noun) in [
        (summary.commands, "command"),
        (summary.edits, "edit"),
        (summary.others, "tool call"),
    ] {
        if count > 0 {
            let plural = if count == 1 { "" } else { "s" };
            label.push_str(&format!(" · {count} {noun}{plural}"));
        }
    }
    Line::from(Span::styled(
        truncate_end(&label, usize::from(width)),
        item_style(theme.muted(), selected, theme),
    ))
}

pub(super) fn push_tool_overflow_line(
    hidden_count: usize,
    selected: bool,
    theme: Theme,
    width: u16,
    lines: &mut Vec<Line<'static>>,
) {
    let label = if hidden_count == 1 {
        "  › 1 more".to_string()
    } else {
        format!("  › {hidden_count} more")
    };
    lines.push(Line::from(Span::styled(
        pad_to_width(&label, width),
        item_style(
            Style::default()
                .fg(theme.muted)
                .add_modifier(Modifier::BOLD),
            selected,
            theme,
        ),
    )));
}

fn running_tool_marker_style(animation_frame: u64) -> Style {
    const PURPLE_FADE: [u8; 6] = [54, 91, 129, 135, 129, 91];
    let color = PURPLE_FADE[(animation_frame as usize) % PURPLE_FADE.len()];
    Style::default()
        .fg(ratatui::style::Color::Indexed(color))
        .add_modifier(Modifier::BOLD)
}

fn assistant_body_style(phase: Option<&str>, theme: Theme) -> Style {
    if is_commentary_phase(phase) {
        theme.commentary()
    } else {
        theme.text()
    }
}

fn assistant_fade_palette(phase: Option<&str>) -> StreamFadePalette {
    if is_commentary_phase(phase) {
        StreamFadePalette::Commentary
    } else {
        StreamFadePalette::Accent
    }
}

fn is_commentary_phase(phase: Option<&str>) -> bool {
    matches!(phase, Some("commentary"))
}

fn pad_to_width(text: &str, width: u16) -> String {
    let width = usize::from(width);
    let used = text.chars().count();
    if used >= width {
        text.to_string()
    } else {
        format!("{text}{}", " ".repeat(width - used))
    }
}

fn format_duration(duration: std::time::Duration) -> String {
    let total_millis = duration.as_millis();
    if total_millis < 1_000 {
        return format!("{}ms", total_millis);
    }

    let total_seconds = duration.as_secs();
    if total_seconds < 10 {
        return format!("{:.1} sec", total_millis as f64 / 1_000.0);
    }
    if total_seconds < 60 {
        return format!("{total_seconds} sec");
    }

    let minutes = total_seconds / 60;
    let seconds = total_seconds % 60;
    if minutes < 60 {
        return format!("{minutes} min {seconds} sec");
    }

    let hours = minutes / 60;
    let minutes = minutes % 60;
    format!("{hours} hr {minutes} min")
}

fn format_compact_count(value: u64) -> String {
    if value < 1_000 {
        return value.to_string();
    }

    const UNITS: &[(u64, &str)] = &[(1_000_000_000, "B"), (1_000_000, "M"), (1_000, "K")];
    let (divisor, unit) = UNITS
        .iter()
        .find(|(divisor, _)| value >= *divisor)
        .copied()
        .unwrap_or((1, ""));
    let whole = value / divisor;
    let remainder = value % divisor;

    if whole >= 10 || remainder == 0 {
        return format!("{whole}{unit}");
    }

    let decimal = (remainder * 10 + divisor / 2) / divisor;
    if decimal == 10 {
        format!("{}{}", whole + 1, unit)
    } else {
        format!("{whole}.{decimal}{unit}")
    }
}

fn item_style(style: Style, selected: bool, theme: Theme) -> Style {
    if selected {
        style
            .bg(theme.selection_bg)
            .fg(theme.selection_fg)
            .add_modifier(Modifier::BOLD)
    } else {
        style
    }
}

pub(super) fn visible_hit_rows(
    area: Rect,
    scroll: usize,
    height: u16,
    row_items: &[(usize, usize)],
) -> Vec<(u16, usize)> {
    let top = scroll;
    let bottom = top + usize::from(height);
    let start = row_items.partition_point(|(row, _)| *row < top);
    row_items[start..]
        .iter()
        .take_while(|(row, _)| *row < bottom)
        .map(|(row, index)| (area.y + (*row - top) as u16, *index))
        .collect()
}

pub(super) fn max_scroll(total_lines: usize, height: u16) -> usize {
    total_lines.saturating_sub(usize::from(height))
}

fn wrap_text(text: &str, max_width: usize) -> Vec<String> {
    let max_width = max_width.max(1);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current_line = String::new();
        for word in paragraph.split_whitespace() {
            if current_line.is_empty() {
                current_line = word.to_string();
            } else if current_line.chars().count() + 1 + word.chars().count() <= max_width {
                current_line.push(' ');
                current_line.push_str(word);
            } else {
                lines.push(current_line);
                current_line = word.to_string();
            }
        }
        if !current_line.is_empty() {
            lines.push(current_line);
        }
    }
    lines
}
