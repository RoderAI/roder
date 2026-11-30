use super::super::super::Theme;
use super::*;

fn visible(lines: &[Line<'_>]) -> Vec<String> {
    lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect()
        })
        .collect()
}

#[test]
fn pipe_table_renders_aligned_grid_without_delimiter_row() {
    let theme = Theme::for_dark_background(true);
    let lines = markdown_lines(
        "| Name | Role |\n| --- | --- |\n| **Ada** | Engineer |\n| Grace | Math |\n",
        theme.text(),
        theme,
        80,
    );
    let text = visible(&lines);
    let bars: Vec<_> = text.iter().filter_map(|line| line.find('│')).collect();
    assert!(
        bars.len() >= 3 && bars.windows(2).all(|pair| pair[0] == pair[1]),
        "columns should share a vertical rule, got {text:?}"
    );
    assert!(
        text.iter().any(|line| line.contains('┼')),
        "header rule should join columns, got {text:?}"
    );
    assert!(
        text.iter()
            .any(|line| line.contains("Ada") && line.contains("Engineer")),
        "bold markers should not widen the name column, got {text:?}"
    );
    assert!(
        text.iter()
            .any(|line| line.contains("Grace") && line.contains("Math")),
        "body columns should line up, got {text:?}"
    );
    assert!(text.iter().all(|line| !line.contains("|---")));
}

#[test]
fn pipe_table_without_outer_pipes_still_aligns() {
    let theme = Theme::for_dark_background(true);
    let lines = markdown_lines(
        "Name | Role\n--- | ---\nAda | Engineer\n",
        theme.text(),
        theme,
        40,
    );
    let text = visible(&lines);
    assert!(
        text.iter()
            .any(|line| line.contains("Ada") && line.contains("Engineer") && line.contains('│')),
        "tables without outer pipes should still grid, got {text:?}"
    );
}

#[test]
fn pipe_table_honors_right_alignment() {
    let theme = Theme::for_dark_background(true);
    let lines = markdown_lines(
        "| Item | Qty |\n| --- | ---: |\n| Ada | 12 |\n",
        theme.text(),
        theme,
        40,
    );
    let text = visible(&lines);
    assert!(
        text.iter().any(|line| line.ends_with("│  12")),
        "numeric column should be right-aligned, got {text:?}"
    );
}

#[test]
fn narrow_table_falls_back_to_labeled_rows() {
    let theme = Theme::for_dark_background(true);
    let lines = markdown_lines(
        "| Name | Role |\n| --- | --- |\n| Ada Lovelace | First programmer |\n",
        theme.text(),
        theme,
        12,
    );
    let text = visible(&lines);
    assert!(
        text.iter().any(|line| line.contains("Name"))
            && text.iter().any(|line| line.contains("Lovelace")),
        "narrow tables should keep each field readable, got {text:?}"
    );
    assert!(text.iter().all(|line| !line.contains('│')));
}

#[test]
fn prose_with_a_pipe_is_not_a_table() {
    let theme = Theme::for_dark_background(true);
    let lines = markdown_lines("Use a | b in prose.\nNext line.\n", theme.text(), theme, 80);
    let text = visible(&lines);
    assert!(text.iter().any(|line| line.contains("a | b")));
    assert!(text.iter().all(|line| !line.contains('│')));
}

#[test]
fn fenced_pipe_table_stays_literal() {
    let theme = Theme::for_dark_background(true);
    let lines = markdown_lines(
        "```\n| A | B |\n| - | - |\n| 1 | 2 |\n```\n",
        theme.text(),
        theme,
        80,
    );
    let text = visible(&lines);
    assert!(text.iter().any(|line| line.contains("| A | B |")));
    assert!(text.iter().all(|line| !line.contains('│')));
}

#[test]
fn unicode_table_columns_use_terminal_cell_widths() {
    let theme = Theme::for_dark_background(true);
    for value in ["\u{540d}\u{79f0}", "\u{1f469}\u{200d}\u{1f4bb}", "e\u{301}"] {
        let body = format!("| K | V |\n| - | - |\n| **{value}** | x |");
        let lines = markdown_lines(&body, theme.text(), theme, 12);
        let text = visible(&lines);
        let positions: Vec<_> = text
            .iter()
            .filter_map(|line| {
                line.find('│')
                    .map(|index| Span::raw(&line[..index]).width())
            })
            .collect();
        assert_eq!(positions.len(), 2, "{text:?}");
        assert_eq!(positions[0], positions[1], "{text:?}");
        assert!(lines.iter().all(|line| line.width() <= 12), "{text:?}");
        assert!(lines.iter().flat_map(|line| &line.spans).any(|span| {
            span.content.contains(value) && span.style.add_modifier.contains(Modifier::BOLD)
        }));
    }
}

#[test]
fn combining_graphemes_do_not_force_a_wider_grid() {
    let theme = Theme::for_dark_background(true);
    let lines = markdown_lines(
        "| K | V |\n| - | - |\n| e\u{301} | x |",
        theme.text(),
        theme,
        5,
    );
    let text = visible(&lines);
    assert!(text.iter().any(|line| line.contains('│')), "{text:?}");
    assert!(lines.iter().all(|line| line.width() <= 5), "{text:?}");
    assert!(text.iter().any(|line| line.contains("e\u{301}")));
}

#[test]
fn narrow_unicode_table_stacks_without_overflowing() {
    let theme = Theme::for_dark_background(true);
    let lines = markdown_lines(
        "| K | V |\n| - | - |\n| \u{540d}\u{79f0} | x |",
        theme.text(),
        theme,
        6,
    );
    let text = visible(&lines);
    assert!(text.iter().all(|line| !line.contains('│')), "{text:?}");
    assert!(lines.iter().all(|line| line.width() <= 6), "{text:?}");
    assert!(text.iter().any(|line| line.contains("\u{540d}\u{79f0}")));
}

#[test]
fn table_wrapping_preserves_graphemes_and_style() {
    let style = Style::default().add_modifier(Modifier::BOLD);
    for (glyph, width) in [
        ("\u{540d}", 2),
        ("\u{1f469}\u{200d}\u{1f4bb}", 2),
        ("e\u{301}", 1),
    ] {
        let content = glyph.repeat(3);
        let chars = styled_chars(&[Span::styled(content, style)]);
        let lines = wrap_styled(&chars, width);
        assert_eq!(lines.len(), 3, "{lines:?}");
        for line in lines {
            assert_eq!(styled_width(&line), width);
            let spans = chars_to_spans(&line);
            assert_eq!(spans.len(), 1);
            assert_eq!(spans[0].content, glyph);
            assert_eq!(spans[0].style, style);
        }
    }
}
