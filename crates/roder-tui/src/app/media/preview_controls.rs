//! `[Open]` and `[Copy]` beneath an inline image, with their click targets.

use std::path::{Path, PathBuf};

use ratatui::{
    layout::{Position, Rect},
    text::{Line, Span},
};

use super::{super::Theme, ImagePreviews};

const OPEN: &str = "[Open]";
const COPY: &str = "[Copy]";
const GAP: &str = "   ";
const WIDTH: u16 = (OPEN.len() + GAP.len() + COPY.len()) as u16;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::app) enum ImageAction {
    Open(PathBuf),
    Copy(PathBuf),
}

pub(super) struct ImageButton {
    area: Rect,
    action: ImageAction,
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
        Span::styled(OPEN, theme.muted()),
        Span::raw(GAP),
        Span::styled(COPY, theme.muted()),
    ])
}

pub(super) fn buttons(path: &Path, area: Rect, row: usize, scroll: usize) -> Vec<ImageButton> {
    let Some(x) = start(area.width) else {
        return Vec::new();
    };
    let Some(y) = row
        .checked_sub(scroll)
        .and_then(|y| u16::try_from(y).ok())
        .filter(|y| *y < area.height)
    else {
        return Vec::new();
    };
    let open = Rect::new(area.x + x, area.y + y, OPEN.len() as u16, 1);
    let copy = Rect::new(
        open.right() + GAP.len() as u16,
        open.y,
        COPY.len() as u16,
        1,
    );
    vec![
        ImageButton {
            area: open,
            action: ImageAction::Open(path.into()),
        },
        ImageButton {
            area: copy,
            action: ImageAction::Copy(path.into()),
        },
    ]
}

impl ImagePreviews {
    pub(in crate::app) fn action_at(&self, column: u16, row: u16) -> Option<ImageAction> {
        self.buttons
            .borrow()
            .iter()
            .find(|button| button.area.contains(Position::new(column, row)))
            .map(|button| button.action.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_targets_match_the_painted_labels_and_follow_scrolling() {
        let area = Rect::new(3, 2, 40, 10);
        let painted = line(area.width, Theme::for_terminal()).to_string();
        let previews = ImagePreviews::default();
        previews
            .buttons
            .borrow_mut()
            .extend(buttons(Path::new("/a.png"), area, 12, 5));
        let y = area.y + 7;
        let open = area.x + painted.find(OPEN).unwrap() as u16;
        let copy = area.x + painted.find(COPY).unwrap() as u16;
        let path = PathBuf::from("/a.png");
        for x in [open, open + 5] {
            assert_eq!(
                previews.action_at(x, y),
                Some(ImageAction::Open(path.clone()))
            );
        }
        for x in [copy, copy + 5] {
            assert_eq!(
                previews.action_at(x, y),
                Some(ImageAction::Copy(path.clone()))
            );
        }
        assert_eq!(previews.action_at(open - 1, y), None);
        assert_eq!(previews.action_at(open + 6, y), None);
        assert_eq!(previews.action_at(open, y + 1), None);
        assert!(buttons(&path, area, 4, 5).is_empty());
        assert!(buttons(&path, area, 15, 5).is_empty());
        assert!(buttons(&path, Rect::new(0, 0, 14, 10), 1, 0).is_empty());
        assert_eq!(line(14, Theme::for_terminal()).width(), 0);
    }
}
