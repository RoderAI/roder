use super::super::shell_summary;
use super::*;

impl ToolTimelineTool {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render(
        &self,
        selected: bool,
        expanded: bool,
        theme: Theme,
        width: u16,
        animation_frame: u64,
        now: OffsetDateTime,
        lines: &mut Vec<Line<'static>>,
    ) {
        // 1. Calculate symbol and style
        let (symbol, symbol_style) =
            tool_status_symbol_and_style(&self.entry.name, self.status, animation_frame, theme);

        let shell_like = is_shell_like_tool(&self.entry.name);
        let command = shell_like.then(|| self.shell_command()).flatten();
        let (t_title, formatted_args) = if shell_like {
            let summary = command.as_deref().map(shell_summary::summarize);
            match summary {
                Some(summary) => (summary.action.into(), summary.detail),
                None => ("Run".into(), String::new()),
            }
        } else {
            (
                tool_title(&self.entry.name),
                format_tool_arguments(&self.entry.arguments),
            )
        };
        let tool_title_style = if self.status == ToolTimelineStatus::Failed {
            theme.error()
        } else if self.status == ToolTimelineStatus::Running {
            theme.text()
        } else if is_read_search_tool(&self.entry.name) {
            Style::default().fg(theme.diff_added)
        } else {
            Style::default().fg(theme.mode_plan)
        };

        // Collapsed shell rows omit timestamps and completed durations. Keep
        // elapsed time for a running command and the full timing on expansion.
        let timing = if !shell_like || expanded {
            let rel = format_tool_elapsed(self.elapsed(now));
            format!(
                "{:02}:{:02}:{:02}  {rel:>RELATIVE_TIME_COLUMN_WIDTH$}",
                self.started_at.hour(),
                self.started_at.minute(),
                self.started_at.second()
            )
        } else if self.status == ToolTimelineStatus::Running {
            format!("  {}", format_tool_elapsed(self.elapsed(now)))
        } else {
            String::new()
        };
        let mut right_width = timing.len();

        // Left width excluding args:
        // - Cursor (2)
        // - Status symbol + space (2)
        // - Expand affordance + space (2)
        // - Tool title length
        // - Double space before args (2)
        let left_width_excluding_args = 2 + 2 + 2 + Span::raw(t_title.as_str()).width() + 2;
        let width_cells = usize::from(width);
        if shell_like && width_cells < left_width_excluding_args + right_width + 12 {
            right_width = 0;
        }
        let gap = usize::from(right_width > 0);
        let args_str = truncate_argument(
            formatted_args,
            width_cells.saturating_sub(left_width_excluding_args + right_width + gap),
        );
        let left_len = left_width_excluding_args + Span::raw(args_str.as_str()).width();
        let pad_len = width_cells.saturating_sub(left_len + right_width);

        // 6. Assemble spans
        let mut spans = Vec::new();

        // Selection Background modifier
        let bg_style = if selected {
            Style::default().bg(theme.selection_bg)
        } else {
            Style::default()
        };

        // Cursor / prefix spaces
        if selected {
            spans.push(Span::styled(
                "▶ ",
                bg_style.fg(theme.mode_plan).add_modifier(Modifier::BOLD),
            ));
        } else {
            spans.push(Span::styled("  ", bg_style));
        }

        // Status Symbol
        spans.push(Span::styled(
            format!("{} ", symbol),
            symbol_style.patch(bg_style),
        ));

        // Expand affordance
        let affordance = if command.is_some()
            || self
                .output
                .as_deref()
                .is_some_and(|out| !out.trim().is_empty())
        {
            if expanded { "▼" } else { "▶" }
        } else {
            " "
        };
        let affordance_style = if selected {
            bg_style.fg(theme.selection_fg)
        } else {
            theme.subtle()
        };
        spans.push(Span::styled(
            format!("{} ", affordance),
            affordance_style.patch(bg_style),
        ));

        // Tool Title
        let title_style = if selected {
            bg_style.fg(theme.selection_fg).add_modifier(Modifier::BOLD)
        } else {
            tool_title_style.add_modifier(Modifier::BOLD)
        };
        spans.push(Span::styled(t_title, title_style));

        // Spacing before args
        spans.push(Span::styled("  ", bg_style));

        // Arguments
        let args_span_style = if selected {
            bg_style.fg(theme.selection_fg)
        } else {
            theme.muted()
        };
        spans.push(Span::styled(args_str, args_span_style));

        if right_width > 0 || selected {
            spans.push(Span::styled(" ".repeat(pad_len), bg_style));
        }
        if right_width > 0 {
            spans.push(Span::styled(timing, args_span_style));
        }

        lines.push(Line::from(spans));
        if expanded && let Some(command) = command {
            for (index, row) in command.lines().enumerate() {
                lines.push(Line::from(vec![
                    Span::styled(if index == 0 { "  $ " } else { "    " }, theme.subtle()),
                    Span::styled(
                        row.replace('\t', "    ").replace(char::is_control, ""),
                        theme.muted(),
                    ),
                ]));
            }
        }

        let diff_preview = tool_diff_preview(&self.entry);
        if let Some(preview) = diff_preview.as_ref() {
            lines.extend(tool_diff_preview_lines(preview, theme, width));
        }

        // While the swarm is still running (no final result yet), show a live
        // "swarm: N/total done" tick fed by AgentSwarmProgress events.
        if self.entry.name == roder_api::subagents::AGENT_SWARM_TOOL_NAME
            && self.status == ToolTimelineStatus::Running
            && self.output.as_deref().is_none_or(|o| o.trim().is_empty())
            && let Some(progress) = self.swarm_progress
        {
            let mut label = format!("swarm: {}/{} done", progress.resolved(), progress.total);
            if progress.failed > 0 || progress.aborted > 0 {
                label.push_str(&format!(
                    " ({} ok, {} failed, {} aborted)",
                    progress.completed, progress.failed, progress.aborted
                ));
            }
            lines.push(Line::from(vec![
                Span::styled("  ↳ ", theme.subtle()),
                Span::styled(label, theme.muted().add_modifier(Modifier::BOLD)),
            ]));
            return;
        }

        // Agent-swarm tool calls render a compact child grid (grouped under the
        // tool call) instead of the raw <agent_swarm_result> block: a summary
        // line always, and per-child outcome/item/agent-id rows when expanded.
        if self.entry.name == roder_api::subagents::AGENT_SWARM_TOOL_NAME
            && let Some(output) = self.output.as_deref()
            && let Some(summary) = agent_swarm_result_summary(output)
        {
            lines.push(Line::from(vec![
                Span::styled("  ↳ ", theme.subtle()),
                Span::styled(
                    format!("swarm: {}", summary.summary),
                    theme.muted().add_modifier(Modifier::BOLD),
                ),
            ]));
            if expanded {
                for child in &summary.children {
                    let child_style = match child.outcome.as_str() {
                        "completed" => theme.muted(),
                        "failed" => theme.error(),
                        _ => theme.subtle(),
                    };
                    lines.push(Line::from(vec![
                        Span::styled("    ", theme.subtle()),
                        Span::styled(child.label(), child_style),
                    ]));
                }
            }
            return;
        }

        let live_tail = self.status == ToolTimelineStatus::Running && shell_like;
        if (expanded || live_tail)
            && let Some(output) = self.output.as_deref()
        {
            let output_lines = if shell_like {
                tail_lines(output, RUNNING_SHELL_TAIL_ROWS.max(24))
            } else {
                output.lines().take(24).collect::<Vec<_>>()
            };
            for line in &output_lines {
                let base_style = if self.status == ToolTimelineStatus::Failed {
                    theme.error()
                } else {
                    theme.muted()
                };
                if shell_like {
                    lines.push(terminal_output_line(line, base_style));
                } else {
                    lines.push(Line::from(vec![
                        Span::styled("  ↳ ", theme.subtle()),
                        Span::styled(line.to_string(), base_style),
                    ]));
                }
            }
            let output_line_count = output.lines().count();
            if output_line_count > 24 {
                let hidden = output_line_count.saturating_sub(output_lines.len());
                let label = if shell_like {
                    format!("… output scrolled, {hidden} earlier lines hidden")
                } else {
                    "output preview truncated in timeline".to_string()
                };
                let notice = Span::styled(label, theme.muted().add_modifier(Modifier::ITALIC));
                if shell_like {
                    lines.push(Line::from(notice));
                } else {
                    lines.push(Line::from(vec![
                        Span::styled("  ↳ ", theme.subtle()),
                        notice,
                    ]));
                }
            }
        }
    }
}

fn truncate_argument(mut value: String, width: usize) -> String {
    if Span::raw(value.as_str()).width() <= width {
        return value;
    }
    if width <= 3 {
        return String::new();
    }
    let mut used = 0;
    let mut utf8 = [0; 4];
    let end = value
        .char_indices()
        .find_map(|(index, ch)| {
            let text: &str = ch.encode_utf8(&mut utf8);
            used += Span::raw(text).width();
            (used > width - 3).then_some(index)
        })
        .unwrap_or(value.len());
    value.truncate(end);
    value.push_str("...");
    value
}

pub(super) fn terminal_output_line(line: &str, base_style: Style) -> Line<'static> {
    Line::from(terminal_output_spans(line, base_style))
}

pub(in crate::app::tool_timeline) fn terminal_output_spans(
    line: &str,
    base_style: Style,
) -> Vec<Span<'static>> {
    // Fast path: plain lines without any ESC byte need a single span and zero CSI scanning.
    if !line.as_bytes().contains(&0x1b) {
        return vec![Span::styled(line.to_string(), base_style)];
    }
    let mut spans = Vec::new();
    let mut current = String::new();
    let mut style = base_style;
    let mut rest = line;
    while let Some(esc_pos) = rest.find('\u{1b}') {
        current.push_str(&rest[..esc_pos]);
        let after_esc = &rest[esc_pos + 1..];
        if let Some(after_csi) = after_esc.strip_prefix('[') {
            let (sequence, remainder) = match after_csi.find('m') {
                Some(end) => (&after_csi[..end], &after_csi[end + 1..]),
                None => (after_csi, ""),
            };
            if !current.is_empty() {
                spans.push(Span::styled(std::mem::take(&mut current), style));
            }
            apply_sgr_sequence(sequence, base_style, &mut style);
            rest = remainder;
        } else {
            current.push('\u{1b}');
            rest = after_esc;
        }
    }
    current.push_str(rest);
    if !current.is_empty() || spans.is_empty() {
        spans.push(Span::styled(current, style));
    }
    spans
}

pub(super) fn apply_sgr_sequence(sequence: &str, base_style: Style, style: &mut Style) {
    let mut stack_buf = [0u16; 16];
    let mut heap_buf: Vec<u16> = Vec::new();
    let mut len = 0usize;
    for part in sequence.split(';') {
        let value = part.parse::<u16>().unwrap_or(0);
        if heap_buf.is_empty() && len < stack_buf.len() {
            stack_buf[len] = value;
            len += 1;
        } else {
            if heap_buf.is_empty() {
                heap_buf.extend_from_slice(&stack_buf[..len]);
            }
            heap_buf.push(value);
        }
    }
    let values: &[u16] = if !heap_buf.is_empty() {
        &heap_buf
    } else if len == 0 {
        &[0]
    } else {
        &stack_buf[..len]
    };
    let mut index = 0;
    while index < values.len() {
        match values[index] {
            0 => *style = base_style,
            1 => style.add_modifier.insert(Modifier::BOLD),
            3 => style.add_modifier.insert(Modifier::ITALIC),
            22 => style.add_modifier.remove(Modifier::BOLD),
            23 => style.add_modifier.remove(Modifier::ITALIC),
            30..=37 => style.fg = Some(ansi_color(values[index] - 30, false)),
            40..=47 => style.bg = Some(ansi_color(values[index] - 40, false)),
            90..=97 => style.fg = Some(ansi_color(values[index] - 90, true)),
            100..=107 => style.bg = Some(ansi_color(values[index] - 100, true)),
            39 => style.fg = base_style.fg,
            49 => style.bg = base_style.bg,
            38 | 48 => {
                let foreground = values[index] == 38;
                if let Some((color, consumed)) = parse_sgr_extended_color(&values[index + 1..]) {
                    if foreground {
                        style.fg = Some(color);
                    } else {
                        style.bg = Some(color);
                    }
                    index += consumed;
                }
            }
            _ => {}
        }
        index += 1;
    }
}

pub(super) fn parse_sgr_extended_color(values: &[u16]) -> Option<(Color, usize)> {
    match values.first().copied()? {
        2 if values.len() >= 4 => Some((
            Color::Rgb(values[1] as u8, values[2] as u8, values[3] as u8),
            4,
        )),
        5 if values.len() >= 2 => Some((Color::Indexed(values[1] as u8), 2)),
        _ => None,
    }
}

pub(super) fn ansi_color(index: u16, bright: bool) -> Color {
    Color::Indexed((if bright { 8 } else { 0 } + index) as u8)
}

/// Compact tool runtime: tenths under 10s so quick tools aren't all `0s`.
pub(super) fn format_tool_elapsed(elapsed: time::Duration) -> String {
    let millis = elapsed.whole_milliseconds().max(0) as u64;
    if millis < 10_000 {
        return format!("{}.{}s", millis / 1_000, (millis % 1_000) / 100);
    }
    let total_seconds = millis / 1_000;
    let minutes = total_seconds / 60;
    let seconds = total_seconds % 60;
    if minutes == 0 {
        format!("{seconds}s")
    } else if seconds == 0 {
        format!("{minutes}m")
    } else {
        format!("{minutes}m {seconds}s")
    }
}

pub(super) fn is_read_search_tool(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("read")
        || n.contains("search")
        || n.contains("grep")
        || n.contains("glob")
        || n.contains("list")
        || n.contains("view")
        || n.contains("find")
}

pub(super) fn tool_status_symbol_and_style(
    name: &str,
    status: ToolTimelineStatus,
    animation_frame: u64,
    theme: Theme,
) -> (&'static str, Style) {
    match status {
        ToolTimelineStatus::Running => ("↻", running_tool_marker_style(animation_frame)),
        ToolTimelineStatus::Failed => ("✘", theme.error()),
        ToolTimelineStatus::Completed => {
            if is_read_search_tool(name) {
                ("✔", Style::default().fg(theme.diff_added))
            } else if name.to_lowercase().contains("patch")
                || name.to_lowercase().contains("edit")
                || name.to_lowercase().contains("write")
            {
                ("◆", Style::default().fg(theme.mode_plan))
            } else {
                ("●", Style::default().fg(theme.mode_plan))
            }
        }
    }
}
