use super::*;
use ratatui::style::Style;

struct XorShift64(u64);

impl XorShift64 {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn gen_range(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }
}

#[test]
fn fuzz_markdown_rendering_with_nested_fences_tables_links_and_tiny_widths() {
    const TOKENS: &[&str] = &[
        "```rust\n",
        "```\n",
        "~~~\n",
        "~~~~\n",
        "# ",
        "###### ",
        "####### ",
        "> ",
        "- ",
        "* ",
        "+ ",
        "1. ",
        "999. ",
        "**",
        "__",
        "`",
        "*",
        "_",
        "[",
        "](",
        ")",
        "[link](https://example.com)",
        "[[nested](inner)](outer)",
        "| a | b | c |\n",
        "| --- | :---: | ---: |\n",
        "| x \\| y | `a|b` | 日本語🦀 |\n",
        "|---|---|",
        "|",
        "\\|",
        "\n",
        "\n\n",
        "   ",
        "word",
        "superlongunbreakabletoken1234567890",
        "日本語テキスト",
        "🦀✨e\u{0301}",
        "\0",
    ];

    let theme = dark_theme();
    let base = Style::default();
    let mut rng = XorShift64(0xCAFE_BABE_2026_1129);

    for _ in 0..350 {
        let count = rng.gen_range(40);
        let mut md = String::with_capacity(count * 8);
        for _ in 0..count {
            md.push_str(TOKENS[rng.gen_range(TOKENS.len())]);
        }
        for width in [0usize, 1, 2, 3, 4, 5, 12, 80] {
            let _ = markdown::markdown_lines(&md, base, theme, width);
        }
    }
}

#[test]
fn fuzz_ansi_terminal_output_with_partial_escapes_and_utf8_chunks() {
    const FRAGMENTS: &[&str] = &[
        "\x1b",
        "\x1b[",
        "\x1b[m",
        "\x1b[0m",
        "\x1b[1;3;31;42m",
        "\x1b[38;2;255;128;64m",
        "\x1b[48;5;208m",
        "\x1b[38;2;10",
        "\x1b[38;5",
        "\x1b[48;2;999;999;999;999m",
        "\x1b[999999999999999999999m",
        "\x1b[; ; ;m",
        "\x1b[2K",
        "\x1b[?25h",
        "\x1b]0;title\x07",
        "\x1b[1;3;22;23;39;49;90;107m",
        "plain ",
        "日本語",
        "🦀",
        "e\u{0301}",
        "\t",
        "\r",
        "\0",
    ];

    let base = Style::default();
    let mut rng = XorShift64(0xA151_C510_2026_1129);

    for _ in 0..400 {
        let count = rng.gen_range(32);
        let mut raw = String::with_capacity(count * 8);
        for _ in 0..count {
            raw.push_str(FRAGMENTS[rng.gen_range(FRAGMENTS.len())]);
        }
        let spans = render::terminal_output_spans(&raw, base);
        assert!(!spans.is_empty());

        // Also simulate arbitrary byte-level truncation / lossy UTF-8 streaming splits.
        let bytes = raw.as_bytes();
        if !bytes.is_empty() {
            let cut = rng.gen_range(bytes.len());
            let prefix = String::from_utf8_lossy(&bytes[..cut]);
            let suffix = String::from_utf8_lossy(&bytes[cut..]);
            assert!(!render::terminal_output_spans(&prefix, base).is_empty());
            assert!(!render::terminal_output_spans(&suffix, base).is_empty());
        }
    }
}

#[test]
fn fuzz_streaming_timeline_render_at_zero_and_tiny_widths_never_panics() {
    const MD_CHUNKS: &[&str] = &[
        "```",
        "rust\nfn main() {}\n",
        "```\n",
        "~~~\n",
        "**bold** ",
        "_ital_ ",
        "[x](https://a.b) ",
        "| a | b |\n| - | - |\n| 1 | 2 |\n",
        "日本語🦀",
        "\n> quote\n- item\n",
    ];
    const ANSI_CHUNKS: &[&str] = &[
        "\x1b[31mred",
        "\x1b[38;2;1;2;3m",
        "\x1b[",
        "0m\nline\n",
        "🦀\x1b[m",
    ];

    let theme = dark_theme();
    let mut rng = XorShift64(0x71DE_F00D_2026_1129);

    for case in 0..40 {
        let mut timeline = TimelineState::default();
        timeline.push_user("fuzz 🦀 日本語");
        for _ in 0..10 {
            let chunk = MD_CHUNKS[rng.gen_range(MD_CHUNKS.len())];
            timeline.push_assistant_delta(chunk, None);
        }
        timeline.push_reasoning_delta("**Thinking**\nstep 1 🦀");
        let tool_id = format!("sh_{case}");
        record_tool(&mut timeline, &tool_id, "shell", r#"{"command":"echo hi"}"#);
        for _ in 0..6 {
            let chunk = ANSI_CHUNKS[rng.gen_range(ANSI_CHUNKS.len())];
            timeline.record_tool_output_delta(&tool_id, chunk);
        }
        if case % 2 == 0 {
            timeline.record_tool_completed(&tool_id, false, None);
        }

        for width in 0..=5u16 {
            for height in 0..=5u16 {
                let _ = timeline.render(theme, Rect::new(0, 0, width, height));
            }
        }
        let _ = timeline.render(theme, Rect::new(0, 0, 80, 24));
    }
}
