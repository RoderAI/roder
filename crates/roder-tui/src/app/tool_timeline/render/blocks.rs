use super::*;

pub(super) fn push_user_block_lines(
    lines: &mut Vec<Line<'static>>,
    body: &str,
    selected: bool,
    theme: Theme,
    width: u16,
) {
    if push_entrypoint_hint_lines(lines, body, selected, theme, width) {
        return;
    }

    let style = item_style(theme.user_surface(), selected, theme);
    let rail_style = item_style(theme.user_rail(), selected, theme);
    let content_width = timeline_block_content_width(width);
    // Prefix widths: " ❯ " = 3, "   " = 3 — text available after prefix.
    let text_width = content_width.saturating_sub(3).max(1);
    push_timeline_block_row(lines, Vec::new(), style, rail_style, width);
    let mut is_first = true;
    for paragraph in body.split('\n') {
        if paragraph.trim().is_empty() {
            let prefix = if is_first { " ❯ " } else { "   " };
            push_timeline_block_text_row(lines, prefix, style, rail_style, width);
            is_first = false;
            continue;
        }
        for wrapped in wrap_text(paragraph, text_width) {
            let prefix = if is_first { " ❯ " } else { "   " };
            is_first = false;
            push_timeline_block_text_row(
                lines,
                &format!("{prefix}{wrapped}"),
                style,
                rail_style,
                width,
            );
        }
    }
    push_timeline_block_row(lines, Vec::new(), style, rail_style, width);
}

pub(super) fn push_timeline_block_text_row(
    lines: &mut Vec<Line<'static>>,
    content: &str,
    style: Style,
    rail_style: Style,
    width: u16,
) {
    let content_width = timeline_block_content_width(width);
    let content = truncate_end(content, content_width);
    push_timeline_block_row(
        lines,
        vec![Span::styled(content, style)],
        style,
        rail_style,
        width,
    );
}

pub(super) fn push_timeline_block_row(
    lines: &mut Vec<Line<'static>>,
    mut content_spans: Vec<Span<'static>>,
    style: Style,
    rail_style: Style,
    width: u16,
) {
    let width = usize::from(width);
    if width == 0 {
        lines.push(Line::from(Span::styled(String::new(), style)));
        return;
    }

    let body_width = width.saturating_sub(1);
    let used = spans_width(&content_spans).min(body_width);
    content_spans.push(Span::styled(
        " ".repeat(body_width.saturating_sub(used)),
        style,
    ));

    let mut spans = Vec::with_capacity(content_spans.len() + 1);
    spans.push(Span::styled("▌", rail_style));
    spans.extend(content_spans);
    lines.push(Line::from(spans));
}

pub(super) fn timeline_block_content_width(width: u16) -> usize {
    usize::from(width).saturating_sub(1)
}

pub(super) fn spans_width(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|span| span.content.chars().count()).sum()
}

pub(super) fn push_body_lines(
    lines: &mut Vec<Line<'static>>,
    marker: impl Into<String>,
    body: &str,
    marker_style: Style,
    body_style: Style,
) {
    let marker = marker.into();
    for (line_index, line) in body.split('\n').enumerate() {
        let marker = if line_index == 0 || marker.is_empty() {
            marker.clone()
        } else {
            "    ".to_string()
        };
        lines.push(Line::from(vec![
            Span::styled(marker, marker_style),
            Span::styled(line.to_string(), body_style),
        ]));
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(super) struct EntrypointHintRow {
    index: String,
    path: String,
    reason: String,
}

pub(super) fn push_entrypoint_hint_lines(
    lines: &mut Vec<Line<'static>>,
    body: &str,
    selected: bool,
    theme: Theme,
    width: u16,
) -> bool {
    let Some(rows) = parse_entrypoint_hint_rows(body) else {
        return false;
    };

    let base_style = item_style(theme.muted(), selected, theme);
    let strong_style = item_style(theme.strong(), selected, theme);
    let path_style = item_style(theme.text(), selected, theme).add_modifier(Modifier::BOLD);
    let accent_style = item_style(theme.accent_soft(), selected, theme);
    let row_count = rows.len();

    lines.push(Line::from(vec![
        Span::styled("  ⌖ ", accent_style),
        Span::styled("Likely entry points", strong_style),
        Span::styled(format!(" ({row_count})"), base_style),
    ]));

    let path_width = rows
        .iter()
        .map(|row| row.path.chars().count())
        .max()
        .unwrap_or(0)
        .min(48);
    for row in rows {
        let index = format!("{:>2}. ", row.index);
        let path = truncate_middle(&row.path, path_width.max(12));
        let path_padding = " ".repeat(path_width.saturating_sub(path.chars().count()));
        let reason = truncate_end(&row.reason, reason_width(width, path_width));
        lines.push(Line::from(vec![
            Span::styled("    ", base_style),
            Span::styled(index, accent_style),
            Span::styled(path, path_style),
            Span::styled(path_padding, base_style),
            Span::styled("  ", base_style),
            Span::styled(reason, base_style),
        ]));
    }

    true
}

pub(super) fn parse_entrypoint_hint_rows(body: &str) -> Option<Vec<EntrypointHintRow>> {
    let mut lines = body.lines();
    let header = lines.next()?.trim();
    if header != "Likely entry points:" {
        return None;
    }

    let rows = lines
        .filter_map(parse_entrypoint_hint_row)
        .collect::<Vec<_>>();
    (!rows.is_empty()).then_some(rows)
}

pub(super) fn parse_entrypoint_hint_row(line: &str) -> Option<EntrypointHintRow> {
    let (index, rest) = line.trim().split_once(". ")?;
    if index.is_empty() || !index.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    let (path, reason) = rest
        .split_once(" - ")
        .unwrap_or((rest, "workspace evidence"));
    let path = path.trim();
    if path.is_empty() {
        return None;
    }

    Some(EntrypointHintRow {
        index: index.to_string(),
        path: path.to_string(),
        reason: reason.trim().to_string(),
    })
}

pub(super) fn reason_width(width: u16, path_width: usize) -> usize {
    usize::from(width)
        .saturating_sub(4) // row indent
        .saturating_sub(4) // numeric index
        .saturating_sub(path_width)
        .saturating_sub(2) // gap before reason
        .max(16)
}

pub(super) fn truncate_middle(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_string();
    }
    if max_chars <= 3 {
        return "...".chars().take(max_chars).collect();
    }

    let head = (max_chars - 3) / 2;
    let tail = max_chars - 3 - head;
    let start = value.chars().take(head).collect::<String>();
    let end = value
        .chars()
        .rev()
        .take(tail)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<String>();
    format!("{start}...{end}")
}

pub(super) fn truncate_end(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_string();
    }
    if max_chars <= 3 {
        return "...".chars().take(max_chars).collect();
    }
    let mut out = value.chars().take(max_chars - 3).collect::<String>();
    out.push_str("...");
    out
}

pub(super) fn push_rendered_body_lines(
    lines: &mut Vec<Line<'static>>,
    marker: impl Into<String>,
    body_lines: Vec<Line<'static>>,
    marker_style: Style,
) {
    let marker = marker.into();
    for (line_index, body_line) in body_lines.into_iter().enumerate() {
        let marker = if line_index == 0 || marker.is_empty() {
            marker.clone()
        } else {
            "    ".to_string()
        };
        let mut spans = Vec::with_capacity(body_line.spans.len() + 1);
        spans.push(Span::styled(marker, marker_style));
        spans.extend(body_line.spans);
        let mut line = Line::from(spans);
        line.style = body_line.style;
        line.alignment = body_line.alignment;
        lines.push(line);
    }
}

pub(super) fn push_reasoning_body_lines(
    lines: &mut Vec<Line<'static>>,
    body: &str,
    body_style: Style,
    selected: bool,
    theme: Theme,
    width: u16,
) {
    let surface_style = item_style(theme.user_surface(), selected, theme);
    let rail_style = item_style(theme.thinking().bg(theme.user_message_bg), selected, theme);
    push_timeline_block_row(lines, Vec::new(), surface_style, rail_style, width);
    for line in body.split('\n') {
        push_timeline_block_row(
            lines,
            vec![
                Span::styled("   ", surface_style),
                Span::styled(line.to_string(), body_style.bg(theme.user_message_bg)),
            ],
            surface_style,
            rail_style,
            width,
        );
    }
    push_timeline_block_row(lines, Vec::new(), surface_style, rail_style, width);
}

pub(super) fn push_reasoning_rendered_lines(
    lines: &mut Vec<Line<'static>>,
    body_lines: Vec<Line<'static>>,
    selected: bool,
    theme: Theme,
    width: u16,
) {
    let surface_style = item_style(theme.user_surface(), selected, theme);
    let rail_style = item_style(theme.thinking().bg(theme.user_message_bg), selected, theme);
    push_timeline_block_row(lines, Vec::new(), surface_style, rail_style, width);
    for body_line in body_lines {
        let mut spans = Vec::with_capacity(body_line.spans.len() + 1);
        spans.push(Span::styled("   ", surface_style));
        spans.extend(body_line.spans.into_iter().map(|span| {
            Span::styled(
                span.content.into_owned(),
                span.style.bg(theme.user_message_bg),
            )
        }));
        push_timeline_block_row(lines, spans, surface_style, rail_style, width);
    }
    push_timeline_block_row(lines, Vec::new(), surface_style, rail_style, width);
}
