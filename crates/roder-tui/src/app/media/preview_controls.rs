//! Mouse targets for inline images: the image itself, and the Open and Copy buttons beneath it.

use std::path::{Path, PathBuf};

use ratatui::{
    layout::Rect,
    text::{Line, Span},
};

use super::super::Theme;
use crate::app::mouse_layer::{MouseAction, MouseLayer};

const OPEN: &str = "  Open  ";
const COPY: &str = "  Copy  ";
const GAP: &str = "  ";
const WIDTH: u16 = (OPEN.len() + GAP.len() + COPY.len()) as u16;
/// A blank row above the buttons, then the buttons.
pub(super) const ROWS: u16 = 2;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::app) enum ImageAction {
    Open(PathBuf),
    Copy(PathBuf),
}

fn start(width: u16) -> Option<u16> {
    Some(width.checked_sub(WIDTH)? / 2)
}

/// Always one row, so hit testing and reserved space agree on narrow terminals too.
pub(super) fn line(width: u16, theme: Theme) -> Line<'static> {
    let Some(x) = start(width) else {
        return Line::raw("");
    };
    Line::from(vec![
        Span::raw(" ".repeat(usize::from(x))),
        Span::styled(OPEN, theme.button()),
        Span::raw(GAP),
        Span::styled(COPY, theme.button()),
    ])
}

/// Clicking anywhere on the visible `picture` opens it and highlights Open. The picture's own cells
/// are never restyled: their color carries the Kitty image ID.
pub(super) fn register(
    path: &Path,
    picture: Option<Rect>,
    area: Rect,
    row: usize,
    scroll: usize,
    mouse: &mut MouseLayer,
) {
    let buttons = button_areas(area, row, scroll);
    let open = MouseAction::Image(ImageAction::Open(path.into()));
    if let Some(picture) = picture {
        match buttons {
            Some((button, _)) => mouse.region(picture, button, open.clone()),
            None => mouse.area(picture, open.clone()),
        }
    }
    if let Some((open_area, copy_area)) = buttons {
        mouse.button(open_area, open);
        mouse.button(
            copy_area,
            MouseAction::Image(ImageAction::Copy(path.into())),
        );
    }
}

fn button_areas(area: Rect, row: usize, scroll: usize) -> Option<(Rect, Rect)> {
    let x = start(area.width)?;
    let y = u16::try_from(row.checked_sub(scroll)?)
        .ok()
        .filter(|y| *y < area.height)?;
    let open = Rect::new(area.x + x, area.y + y, OPEN.len() as u16, 1);
    let copy = Rect::new(
        open.right() + GAP.len() as u16,
        open.y,
        COPY.len() as u16,
        1,
    );
    Some((open, copy))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_targets_match_the_painted_labels_and_follow_scrolling() {
        let area = Rect::new(3, 2, 40, 10);
        let painted = line(area.width, Theme::for_terminal()).to_string();
        let path = PathBuf::from("/a.png");
        let mut mouse = MouseLayer::default();
        register(&path, None, area, 12, 5, &mut mouse);
        let y = area.y + 7;
        let open = area.x + painted.find(OPEN).unwrap() as u16;
        let copy = area.x + painted.find(COPY).unwrap() as u16;
        let action = |action| Some(MouseAction::Image(action));
        for x in [open, open + 7] {
            assert_eq!(
                mouse.action_at(x, y),
                action(ImageAction::Open(path.clone()))
            );
        }
        for x in [copy, copy + 7] {
            assert_eq!(
                mouse.action_at(x, y),
                action(ImageAction::Copy(path.clone()))
            );
        }
        assert_eq!(mouse.action_at(open - 1, y), None);
        assert_eq!(mouse.action_at(open + 8, y), None);
        assert_eq!(mouse.action_at(open, y + 1), None);
        assert!(button_areas(area, 4, 5).is_none());
        assert!(button_areas(area, 15, 5).is_none());
        assert!(button_areas(Rect::new(0, 0, 17, 10), 1, 0).is_none());
        assert_eq!(line(17, Theme::for_terminal()).width(), 0);
    }
}
