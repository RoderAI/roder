use ratatui::{Terminal, backend::TestBackend, buffer::Buffer};

use super::*;
use crate::app::composer::composer_textarea;

fn chrome(mode: ComposerMode, policy_mode: PolicyMode) -> ComposerChrome<'static> {
    ComposerChrome {
        theme: Theme::for_dark_background(true),
        mode,
        policy_mode,
        agent_mode: None,
        model: "gpt-5.5",
    }
}

fn styled(chrome: ComposerChrome<'_>, text: &str) -> TextArea<'static> {
    let mut composer = composer_textarea(chrome.theme);
    composer.insert_str(text);
    apply_composer_style(&mut composer, chrome);
    composer
}

fn render(chrome: ComposerChrome<'_>, text: &str, width: u16, height: Option<u16>) -> Buffer {
    render_with_hints(chrome, text, width, height, &[])
}

fn render_with_hints(
    chrome: ComposerChrome<'_>,
    text: &str,
    width: u16,
    height: Option<u16>,
    hints: &[String],
) -> Buffer {
    let mut composer = styled(chrome, text);
    let height = height.unwrap_or_else(|| composer_height(&mut composer, width).max(1));
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("terminal");
    terminal
        .draw(|f| render_composer(f, f.area(), &composer, chrome, hints))
        .expect("draw");
    terminal.backend().buffer().clone()
}

fn lines(buffer: &Buffer) -> Vec<String> {
    let area = buffer.area;
    (area.y..area.bottom())
        .map(|y| {
            (area.x..area.right())
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect()
}

#[test]
fn empty_composer_is_four_rows_with_bar_and_info_line() {
    let rows = lines(&render(
        chrome(ComposerMode::Chat, PolicyMode::Bypass),
        "",
        40,
        None,
    ));
    assert_eq!(rows.len(), 4, "{rows:#?}");
    assert!(rows.iter().all(|row| row.starts_with(BAR)), "{rows:#?}");
    assert!(rows[1].contains("Ask Roder"), "{rows:#?}");
    assert_eq!(rows[3], format!("{BAR} gpt-5.5"));
}

#[test]
fn bypass_is_unlabeled_and_uses_the_accent_bar() {
    let chrome = chrome(ComposerMode::Chat, PolicyMode::Bypass);
    let buffer = render(chrome, "hi", 40, None);
    assert!(!lines(&buffer).join("\n").to_lowercase().contains("bypass"));
    assert_eq!(buffer[(0, 0)].fg, chrome.theme.accent);
}

#[test]
fn alternate_modes_label_the_info_line_and_color_the_bar() {
    let chrome = chrome(ComposerMode::Chat, PolicyMode::Default);
    let buffer = render(chrome, "hi", 40, None);
    assert_eq!(lines(&buffer)[3], format!("{BAR} Approve  gpt-5.5"));
    assert_eq!(buffer[(0, 0)].fg, chrome.theme.mode_default);
}

#[test]
fn shell_input_is_labeled_shell() {
    let rows = lines(&render(
        chrome(ComposerMode::Shell, PolicyMode::Bypass),
        "!ls",
        40,
        None,
    ));
    assert_eq!(rows[3], format!("{BAR} shell  gpt-5.5"));
}

#[test]
fn mode_and_model_stay_visible_when_hints_do_not_fit() {
    let hints = ["left: 1 agent", "tab queue", "? shortcuts"].map(str::to_string);
    let chrome = chrome(ComposerMode::Chat, PolicyMode::Default);
    let wide = lines(&render_with_hints(chrome, "", 70, None, &hints));
    assert_eq!(
        wide[3],
        format!("{BAR} Approve  gpt-5.5  left: 1 agent  tab queue  ? shortcuts")
    );
    let narrow = lines(&render_with_hints(chrome, "", 31, None, &hints));
    assert_eq!(narrow[3], format!("{BAR} Approve  gpt-5.5  tab queue"));
}

#[test]
fn composer_grows_with_content_up_to_the_limit() {
    let text = (0..20)
        .map(|i| format!("line {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut composer = styled(chrome(ComposerMode::Chat, PolicyMode::Bypass), &text);
    assert_eq!(
        composer_height(&mut composer, 80),
        CHROME_ROWS + MAX_TEXT_ROWS
    );
}

#[test]
fn renders_at_tiny_sizes_without_panicking() {
    let chrome = chrome(ComposerMode::Chat, PolicyMode::Default);
    for (width, height) in [(1, 1), (2, 1), (3, 2), (12, 3), (200, 4)] {
        render(chrome, "a long prompt that wraps", width, Some(height));
    }
}
