use ratatui::{Terminal, backend::TestBackend, style::Color, text::Text};

use super::*;

fn meta() -> RoadmapWorkspaceMeta {
    RoadmapWorkspaceMeta {
        model: "test-model".to_string(),
        status: "ready".to_string(),
        active_turn: false,
        spinner: String::new(),
    }
}

#[test]
fn roadmap_side_panels_paint_the_themed_surface() {
    let mut theme = Theme::for_dark_background(true);
    theme.body_background = Some(Color::Rgb(0x12, 0x34, 0x56));
    theme.dialog_bg = Color::Rgb(0x12, 0x34, 0x56);

    let state = RoadmapModeState::new(None);
    let mut terminal = Terminal::new(TestBackend::new(90, 24)).unwrap();
    terminal
        .draw(|frame| {
            render_roadmap_workspace(
                frame,
                frame.area(),
                &state,
                theme,
                meta(),
                Text::default(),
                &mut MouseLayer::default(),
            );
        })
        .unwrap();

    let buffer = terminal.backend().buffer();
    assert_eq!(
        buffer[(1, 3)].style().bg,
        Some(Color::Rgb(0x12, 0x34, 0x56))
    );
    assert_eq!(
        buffer[(30, 3)].style().bg,
        Some(Color::Rgb(0x12, 0x34, 0x56))
    );
    assert_eq!(
        buffer[(65, 3)].style().bg,
        Some(Color::Rgb(0x12, 0x34, 0x56))
    );
}
