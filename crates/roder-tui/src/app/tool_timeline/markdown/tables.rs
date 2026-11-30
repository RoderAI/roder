use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    LinkTargets, Theme, chars_to_spans, inline_spans, spans_char_width, styled_chars, styled_width,
    wrap_styled,
};

#[derive(Clone, Copy)]
enum ColumnAlign {
    Left,
    Right,
    Center,
}

/// A GFM pipe table is a header row, a delimiter row, then body rows. Render it
/// as an aligned grid when it fits, otherwise as labeled rows so wrapping does
/// not smash the columns together.
pub(super) fn take_markdown_table(
    raw_lines: &[&str],
    base_style: Style,
    theme: Theme,
    max_width: usize,
    targets: &mut LinkTargets,
) -> Option<(usize, Vec<Line<'static>>)> {
    if raw_lines.len() < 2 {
        return None;
    }
    let header = split_table_cells(raw_lines[0].trim())?;
    let aligns = separator_alignments(raw_lines[1].trim())?;
    if header.is_empty() || header.len() != aligns.len() {
        return None;
    }

    let mut rows = Vec::new();
    let mut consumed = 2;
    while consumed < raw_lines.len() {
        let trimmed = raw_lines[consumed].trim();
        if trimmed.is_empty()
            || trimmed.starts_with("```")
            || trimmed.starts_with("~~~")
            || separator_alignments(trimmed).is_some()
        {
            break;
        }
        let Some(cells) = split_table_cells(trimmed) else {
            break;
        };
        rows.push(cells);
        consumed += 1;
    }

    Some((
        consumed,
        render_markdown_table(
            &header, &aligns, &rows, base_style, theme, max_width, targets,
        ),
    ))
}

fn split_table_cells(line: &str) -> Option<Vec<String>> {
    if !line.contains('|') {
        return None;
    }
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut chars = line.chars().peekable();
    let mut in_code = false;
    while let Some(ch) = chars.next() {
        if ch == '`' {
            in_code = !in_code;
            cell.push(ch);
            continue;
        }
        if ch == '\\' && !in_code {
            if chars.peek() == Some(&'|') {
                chars.next();
                cell.push('|');
            } else if let Some(next) = chars.next() {
                cell.push('\\');
                cell.push(next);
            } else {
                cell.push('\\');
            }
            continue;
        }
        if ch == '|' && !in_code {
            cells.push(cell.trim().to_string());
            cell.clear();
            continue;
        }
        cell.push(ch);
    }
    cells.push(cell.trim().to_string());
    if cells.first().is_some_and(String::is_empty) {
        cells.remove(0);
    }
    if cells.last().is_some_and(String::is_empty) {
        cells.pop();
    }
    (!cells.is_empty()).then_some(cells)
}

fn separator_alignments(line: &str) -> Option<Vec<ColumnAlign>> {
    let cells = split_table_cells(line)?;
    cells
        .iter()
        .map(|cell| align_of_separator_cell(cell))
        .collect()
}

fn align_of_separator_cell(cell: &str) -> Option<ColumnAlign> {
    let cell = cell.trim();
    if cell.is_empty() {
        return None;
    }
    let left = cell.starts_with(':');
    let right = cell.ends_with(':');
    let dashes = cell.trim_matches(':');
    if dashes.is_empty() || !dashes.bytes().all(|byte| byte == b'-') {
        return None;
    }
    Some(match (left, right) {
        (true, true) => ColumnAlign::Center,
        (false, true) => ColumnAlign::Right,
        _ => ColumnAlign::Left,
    })
}

fn render_markdown_table(
    header: &[String],
    aligns: &[ColumnAlign],
    rows: &[Vec<String>],
    base_style: Style,
    theme: Theme,
    max_width: usize,
    targets: &mut LinkTargets,
) -> Vec<Line<'static>> {
    let columns = header.len();
    let header_style = base_style.add_modifier(Modifier::BOLD);
    let header_plain: Vec<Vec<(String, Style)>> = header
        .iter()
        .map(|cell| styled_chars(&inline_spans(cell, header_style, theme, targets)))
        .collect();
    let body_plain: Vec<Vec<Vec<(String, Style)>>> = rows
        .iter()
        .map(|row| {
            (0..columns)
                .map(|column| {
                    let cell = row.get(column).map(String::as_str).unwrap_or("");
                    styled_chars(&inline_spans(cell, base_style, theme, targets))
                })
                .collect()
        })
        .collect();
    let preferred: Vec<usize> = (0..columns)
        .map(|column| {
            let header_width = styled_width(&header_plain[column]).max(1);
            let body_width = body_plain
                .iter()
                .map(|row| styled_width(&row[column]))
                .max()
                .unwrap_or(0);
            header_width.max(body_width).max(1)
        })
        .collect();
    let floors: Vec<usize> = (0..columns)
        .map(|column| {
            let header_word = longest_word(&header_plain[column]);
            let body_word = body_plain
                .iter()
                .map(|row| longest_word(&row[column]))
                .max()
                .unwrap_or(1);
            header_word.max(body_word).max(1)
        })
        .collect();

    if let Some(widths) = fit_column_widths(&preferred, &floors, max_width) {
        render_table_grid(
            &header_plain,
            &body_plain,
            aligns,
            &widths,
            base_style,
            theme,
        )
    } else {
        render_table_stacked(header, rows, base_style, theme, max_width, targets)
    }
}

fn longest_word(chars: &[(String, Style)]) -> usize {
    chars
        .split(|(ch, _)| ch == " ")
        .map(styled_width)
        .max()
        .unwrap_or(1)
        .max(1)
}

fn fit_column_widths(
    preferred: &[usize],
    floors: &[usize],
    max_width: usize,
) -> Option<Vec<usize>> {
    let columns = preferred.len();
    if columns == 0 {
        return Some(Vec::new());
    }
    if max_width == 0 {
        return Some(preferred.to_vec());
    }
    let overhead = 3 * columns.saturating_sub(1);
    let budget = max_width.saturating_sub(overhead);
    if floors.iter().sum::<usize>() > budget {
        return None;
    }
    if preferred.iter().sum::<usize>() <= budget {
        return Some(preferred.to_vec());
    }

    let mut widths = preferred.to_vec();
    let mut excess = widths.iter().sum::<usize>() - budget;
    while excess > 0 {
        let shrinkable: Vec<usize> = (0..columns)
            .filter(|&index| widths[index] > floors[index])
            .collect();
        if shrinkable.is_empty() {
            return None;
        }
        let share = (excess / shrinkable.len()).max(1);
        let mut cut_any = false;
        for index in shrinkable {
            if excess == 0 {
                break;
            }
            let room = widths[index] - floors[index];
            let cut = share.min(room).min(excess);
            if cut == 0 {
                continue;
            }
            widths[index] -= cut;
            excess -= cut;
            cut_any = true;
        }
        if !cut_any {
            return None;
        }
    }
    Some(widths)
}

fn render_table_grid(
    header: &[Vec<(String, Style)>],
    rows: &[Vec<Vec<(String, Style)>>],
    aligns: &[ColumnAlign],
    widths: &[usize],
    base_style: Style,
    theme: Theme,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    push_wrapped_grid_row(&mut lines, header, aligns, widths, base_style, theme);
    lines.push(grid_rule(widths, theme));
    for row in rows {
        push_wrapped_grid_row(&mut lines, row, aligns, widths, base_style, theme);
    }
    lines
}

fn push_wrapped_grid_row(
    lines: &mut Vec<Line<'static>>,
    cells: &[Vec<(String, Style)>],
    aligns: &[ColumnAlign],
    widths: &[usize],
    base_style: Style,
    theme: Theme,
) {
    let wrapped: Vec<Vec<Vec<(String, Style)>>> = cells
        .iter()
        .zip(widths)
        .map(|(cell, width)| wrap_styled(cell, *width))
        .collect();
    let height = wrapped.iter().map(Vec::len).max().unwrap_or(1).max(1);
    for line_index in 0..height {
        lines.push(grid_row(
            &wrapped, line_index, aligns, widths, base_style, theme,
        ));
    }
}

fn grid_row(
    wrapped: &[Vec<Vec<(String, Style)>>],
    line_index: usize,
    aligns: &[ColumnAlign],
    widths: &[usize],
    base_style: Style,
    theme: Theme,
) -> Line<'static> {
    let mut spans = Vec::new();
    for (index, width) in widths.iter().enumerate() {
        if index > 0 {
            spans.push(Span::styled(" ", base_style));
            spans.push(Span::styled("│", theme.border()));
            spans.push(Span::styled(" ", base_style));
        }
        let cell = wrapped
            .get(index)
            .and_then(|lines| lines.get(line_index))
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let align = aligns.get(index).copied().unwrap_or(ColumnAlign::Left);
        spans.extend(chars_to_spans(&pad_styled(cell, *width, align, base_style)));
    }
    Line::from(spans)
}

fn grid_rule(widths: &[usize], theme: Theme) -> Line<'static> {
    let mut rule = String::new();
    for (index, width) in widths.iter().enumerate() {
        if index > 0 {
            rule.push_str("─┼─");
        }
        rule.push_str(&"─".repeat(*width));
    }
    Line::from(Span::styled(rule, theme.border()))
}

fn render_table_stacked(
    header: &[String],
    rows: &[Vec<String>],
    base_style: Style,
    theme: Theme,
    max_width: usize,
    targets: &mut LinkTargets,
) -> Vec<Line<'static>> {
    if rows.is_empty() {
        return vec![Line::from(inline_spans(
            &header.join("  "),
            base_style.add_modifier(Modifier::BOLD),
            theme,
            targets,
        ))];
    }
    let mut lines = Vec::new();
    for (record_index, record) in rows.iter().enumerate() {
        if record_index > 0 {
            lines.push(Line::raw(""));
        }
        for (column, label) in header.iter().enumerate() {
            let value = record.get(column).map(String::as_str).unwrap_or("");
            lines.extend(stacked_field(
                label, value, base_style, theme, max_width, targets,
            ));
        }
    }
    lines
}

fn stacked_field(
    label: &str,
    value: &str,
    base_style: Style,
    theme: Theme,
    max_width: usize,
    targets: &mut LinkTargets,
) -> Vec<Line<'static>> {
    let label_spans = inline_spans(
        label,
        theme.subtle().add_modifier(Modifier::BOLD),
        theme,
        targets,
    );
    let value_spans = inline_spans(value, base_style, theme, targets);
    let label_width = spans_char_width(&label_spans);
    let value_width = spans_char_width(&value_spans);
    let inline_width = label_width + 2 + value_width;
    if max_width == 0 || inline_width <= max_width.max(1) {
        let mut spans = label_spans;
        spans.push(Span::styled("  ".to_string(), base_style));
        spans.extend(value_spans);
        return vec![Line::from(spans)];
    }

    let mut lines: Vec<_> = wrap_styled(&styled_chars(&label_spans), max_width.max(1))
        .iter()
        .map(|line| Line::from(chars_to_spans(line)))
        .collect();
    let indent = max_width.saturating_sub(2).min(2);
    let value_budget = max_width.saturating_sub(indent).max(1);
    for wrapped in wrap_styled(&styled_chars(&value_spans), value_budget) {
        let mut spans = vec![Span::styled(" ".repeat(indent), theme.subtle())];
        spans.extend(chars_to_spans(&wrapped));
        lines.push(Line::from(spans));
    }
    lines
}

fn pad_styled(
    chars: &[(String, Style)],
    width: usize,
    align: ColumnAlign,
    pad_style: Style,
) -> Vec<(String, Style)> {
    let gap = width.saturating_sub(styled_width(chars));
    let (left, right) = match align {
        ColumnAlign::Left => (0, gap),
        ColumnAlign::Right => (gap, 0),
        ColumnAlign::Center => (gap / 2, gap - gap / 2),
    };
    let mut padded = Vec::with_capacity(width);
    padded.extend(std::iter::repeat_n((" ".to_string(), pad_style), left));
    padded.extend(chars.iter().cloned());
    padded.extend(std::iter::repeat_n((" ".to_string(), pad_style), right));
    padded
}
