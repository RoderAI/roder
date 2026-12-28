mod tables;
#[cfg(test)]
mod tests;

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::super::Theme;
use super::super::transcript_hyperlinks::LinkTargets;
use crate::transcript::links::{self, MarkdownLink};

#[cfg(test)]
pub(super) fn markdown_lines(
    body: &str,
    base_style: Style,
    theme: Theme,
    max_width: usize,
) -> Vec<Line<'static>> {
    markdown_with_links(
        body,
        base_style,
        theme,
        max_width,
        &mut LinkTargets::default(),
    )
}

pub(super) fn markdown_with_links(
    body: &str,
    base_style: Style,
    theme: Theme,
    max_width: usize,
    targets: &mut LinkTargets,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut in_code_block = false;
    let raw_lines: Vec<&str> = body.lines().collect();
    let mut index = 0;

    while index < raw_lines.len() {
        let line = raw_lines[index].trim_end();
        let trimmed = line.trim_start();

        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code_block = !in_code_block;
            index += 1;
            continue;
        }

        if in_code_block {
            lines.push(Line::from(vec![
                Span::styled("    ", theme.subtle()),
                Span::styled(line.to_string(), base_style.add_modifier(Modifier::BOLD)),
            ]));
            index += 1;
            continue;
        }

        if let Some((consumed, table_lines)) =
            take_markdown_table(&raw_lines[index..], base_style, theme, max_width, targets)
        {
            lines.extend(table_lines);
            index += consumed;
            continue;
        }

        if trimmed.is_empty() {
            lines.push(Line::raw(""));
            index += 1;
            continue;
        }

        if let Some(heading) = heading_text(trimmed) {
            lines.push(Line::from(inline_spans(
                heading,
                base_style.add_modifier(Modifier::BOLD),
                theme,
                targets,
            )));
            index += 1;
            continue;
        }

        if let Some(quote) = trimmed.strip_prefix('>') {
            let quote = quote.trim_start();
            let mut spans = vec![Span::styled("> ", theme.subtle())];
            spans.extend(inline_spans(
                quote,
                base_style.add_modifier(Modifier::ITALIC),
                theme,
                targets,
            ));
            lines.push(Line::from(spans));
            index += 1;
            continue;
        }

        if let Some(rest) = unordered_list_item(trimmed) {
            let mut spans = vec![Span::styled("- ", theme.subtle())];
            spans.extend(inline_spans(rest, base_style, theme, targets));
            lines.push(Line::from(spans));
            index += 1;
            continue;
        }

        if let Some((marker, rest)) = ordered_list_item(trimmed) {
            let mut spans = vec![Span::styled(marker, theme.subtle())];
            spans.extend(inline_spans(rest, base_style, theme, targets));
            lines.push(Line::from(spans));
            index += 1;
            continue;
        }

        lines.push(Line::from(inline_spans(
            trimmed, base_style, theme, targets,
        )));
        index += 1;
    }

    if body.ends_with('\n') {
        lines.push(Line::raw(""));
    }

    lines
}

fn heading_text(line: &str) -> Option<&str> {
    let hashes = line.chars().take_while(|ch| *ch == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = line.get(hashes..)?;
    rest.strip_prefix(' ').map(str::trim)
}

fn unordered_list_item(line: &str) -> Option<&str> {
    ["- ", "* ", "+ "]
        .iter()
        .find_map(|marker| line.strip_prefix(marker).map(str::trim_start))
}

fn ordered_list_item(line: &str) -> Option<(String, &str)> {
    let dot = line.find('.')?;
    if dot == 0 || !line[..dot].chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    let rest = line.get(dot + 1..)?.strip_prefix(' ')?;
    Some((format!("{}. ", &line[..dot]), rest.trim_start()))
}

const MAX_INLINE_DEPTH: u8 = 4;

fn inline_spans(
    text: &str,
    base_style: Style,
    theme: Theme,
    targets: &mut LinkTargets,
) -> Vec<Span<'static>> {
    inline_spans_with_depth(text, base_style, theme, targets, 0)
}

fn inline_spans_with_depth(
    text: &str,
    base_style: Style,
    theme: Theme,
    targets: &mut LinkTargets,
    depth: u8,
) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut rest = text;

    while !rest.is_empty() {
        let Some((pos, mark)) = next_mark(rest) else {
            spans.push(Span::styled(rest.to_string(), base_style));
            break;
        };

        if pos > 0 {
            spans.push(Span::styled(rest[..pos].to_string(), base_style));
            rest = &rest[pos..];
            continue;
        }

        match mark {
            InlineMark::Token(token) => {
                let before = &text[..text.len() - rest.len()];
                let Some(content) = emphasis_content(before, rest, token) else {
                    spans.push(Span::styled(token, base_style));
                    rest = &rest[token.len()..];
                    continue;
                };
                let style = base_style.add_modifier(match token {
                    "*" | "_" => Modifier::ITALIC,
                    _ => Modifier::BOLD,
                });
                if token == "`" || depth >= MAX_INLINE_DEPTH {
                    spans.push(Span::styled(content.to_string(), style));
                } else {
                    spans.extend(inline_spans_with_depth(
                        content,
                        style,
                        theme,
                        targets,
                        depth + 1,
                    ));
                }
                rest = &rest[content.len() + 2 * token.len()..];
            }
            InlineMark::Link(link) => {
                push_link_spans(&mut spans, &link, base_style, theme, targets, depth);
                rest = &rest[link.consumed..];
            }
        }
    }

    spans
}

enum InlineMark {
    Token(&'static str),
    Link(MarkdownLink),
}

fn next_mark(text: &str) -> Option<(usize, InlineMark)> {
    let mut best: Option<(usize, InlineMark)> = None;
    for token in ["**", "__", "`", "*", "_"] {
        if let Some(index) = text.find(token) {
            if best
                .as_ref()
                .is_none_or(|(best_index, _)| index < *best_index)
            {
                best = Some((index, InlineMark::Token(token)));
            }
        }
    }
    if let Some(index) = links::find_link_start(text) {
        if let Some(link) = links::parse_leading_markdown_link(&text[index..]) {
            if best
                .as_ref()
                .is_none_or(|(best_index, _)| index < *best_index)
            {
                best = Some((index, InlineMark::Link(link)));
            }
        }
    }
    best
}

/// The text between the emphasis mark that starts `text` and its closing mark.
fn emphasis_content<'a>(before: &str, text: &'a str, token: &str) -> Option<&'a str> {
    let body = &text[token.len()..];
    if token == "`" {
        return body.find('`').map(|end| &body[..end]);
    }
    // Underscores inside words are part of names such as `foo_bar_baz`.
    let intraword = token.starts_with('_');
    if body.starts_with(char::is_whitespace)
        || (intraword && before.ends_with(char::is_alphanumeric))
    {
        return None;
    }
    let mark = token.chars().next()?;
    let mut index = 0;
    while let Some(ch) = body[index..].chars().next() {
        let rest = &body[index..];
        // Marks inside code and link destinations do not close emphasis.
        if ch == '`'
            && let Some(end) = rest[1..].find('`')
        {
            index += end + 2;
            continue;
        }
        if matches!(ch, '[' | '!' | '<' | 'h')
            && links::can_start_link(&body[..index], rest)
            && let Some(link) = links::parse_leading_markdown_link(rest)
        {
            index += link.consumed;
            continue;
        }
        if ch != mark {
            index += ch.len_utf8();
            continue;
        }
        let run = rest.chars().take_while(|ch| *ch == mark).count();
        let closes = index > 0
            && !body[..index].ends_with(char::is_whitespace)
            && !(intraword && rest[run..].starts_with(char::is_alphanumeric))
            && (run == token.len() || run >= 3);
        if closes {
            // In `**a *b***` the inner emphasis closes first.
            return Some(&body[..index + run - token.len()]);
        }
        index += run;
    }
    None
}

fn push_link_spans(
    spans: &mut Vec<Span<'static>>,
    link: &MarkdownLink,
    base_style: Style,
    theme: Theme,
    targets: &mut LinkTargets,
    depth: u8,
) {
    let visible = if link.label.is_empty() {
        link.destination.as_str()
    } else {
        link.label.as_str()
    };
    let inner = if link.label.is_empty() || depth >= MAX_INLINE_DEPTH {
        vec![Span::styled(visible.to_string(), base_style)]
    } else {
        inline_spans_with_depth(visible, base_style, theme, targets, depth + 1)
    };
    let style = targets.tag_url(&link.destination, theme.link());
    if inner.is_empty() {
        spans.push(Span::styled(visible.to_string(), base_style.patch(style)));
        return;
    }
    for span in inner {
        spans.push(Span::styled(span.content, span.style.patch(style)));
    }
}

use tables::take_markdown_table;

fn styled_chars(spans: &[Span<'_>]) -> Vec<(String, Style)> {
    let mut out = Vec::new();
    for span in spans {
        out.extend(
            span.styled_graphemes(Style::default())
                .map(|grapheme| (grapheme.symbol.to_string(), grapheme.style)),
        );
    }
    out
}

fn spans_char_width(spans: &[Span<'_>]) -> usize {
    spans.iter().map(Span::width).sum()
}

fn styled_width(chars: &[(String, Style)]) -> usize {
    chars
        .iter()
        .map(|(symbol, _)| Span::raw(symbol.as_str()).width())
        .sum()
}

fn wrap_styled(chars: &[(String, Style)], width: usize) -> Vec<Vec<(String, Style)>> {
    if width == 0 || chars.is_empty() {
        return vec![if chars.is_empty() {
            Vec::new()
        } else {
            chars.to_vec()
        }];
    }
    let mut lines = Vec::new();
    let mut current = Vec::new();
    let mut last_break = None;
    for item in chars {
        current.push(item.clone());
        if item.0 == " " {
            last_break = Some(current.len());
        }
        if styled_width(&current) <= width || current.len() == 1 {
            continue;
        }
        if let Some(break_at) = last_break.filter(|at| *at > 0 && *at < current.len()) {
            let next = current.split_off(break_at);
            if current.last().is_some_and(|(ch, _)| ch == " ") {
                current.pop();
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            current = next;
            trim_leading_spaces(&mut current);
            last_break = current
                .iter()
                .rposition(|(ch, _)| ch == " ")
                .map(|index| index + 1);
        } else {
            let overflow = current.pop().unwrap();
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            current = vec![overflow];
            trim_leading_spaces(&mut current);
            last_break = None;
        }
    }
    if !current.is_empty() || lines.is_empty() {
        lines.push(current);
    }
    lines
}

fn trim_leading_spaces(chars: &mut Vec<(String, Style)>) {
    let skip = chars.iter().take_while(|(ch, _)| ch == " ").count();
    if skip > 0 {
        chars.drain(..skip);
    }
}

fn chars_to_spans(chars: &[(String, Style)]) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut current = String::new();
    let mut style = Style::default();
    for (index, (ch, ch_style)) in chars.iter().enumerate() {
        if index == 0 {
            style = *ch_style;
        } else if *ch_style != style {
            spans.push(Span::styled(std::mem::take(&mut current), style));
            style = *ch_style;
        }
        current.push_str(ch);
    }
    if !current.is_empty() {
        spans.push(Span::styled(current, style));
    }
    spans
}
