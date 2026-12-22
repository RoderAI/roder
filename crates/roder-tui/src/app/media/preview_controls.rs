//! Mouse targets for inline images: the image itself, and the Open and Copy buttons beneath it.

use std::path::{Path, PathBuf};

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::super::{Theme, video::Video};
use crate::app::mouse_layer::{MouseAction, MouseLayer};

const OPEN: &str = "  Open  ";
const COPY: &str = "  Copy  ";
/// The same width as [`PAUSE`], which is painted over it during playback.
const PLAY: &str = "  Play   ";
const PAUSE: &str = "  Pause  ";
const GAP: &str = "  ";
/// A blank row above the buttons, then the buttons.
pub(super) const ROWS: u16 = 2;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::app) enum ImageAction {
    Open(PathBuf),
    Copy(PathBuf),
    /// Play or pause the video with this preview ID.
    ToggleVideo(u64),
}

/// Buttons beneath a preview. Clicking the picture does what the first one does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Controls {
    Image,
    Video,
    /// A video this terminal can show only as a still.
    Poster,
}

impl Controls {
    fn labels(self) -> &'static [&'static str] {
        match self {
            Self::Image => &[OPEN, COPY],
            Self::Video => &[PLAY, OPEN],
            Self::Poster => &[OPEN],
        }
    }

    fn start(self, width: u16) -> Option<u16> {
        let labels = self.labels();
        let used = labels.iter().map(|label| label.len()).sum::<usize>()
            + GAP.len() * labels.len().saturating_sub(1);
        Some(width.checked_sub(used as u16)? / 2)
    }
}

/// Always one row, so hit testing and reserved space agree on narrow terminals too.
pub(super) fn line(controls: Controls, width: u16, theme: Theme) -> Line<'static> {
    let Some(x) = controls.start(width) else {
        return Line::raw("");
    };
    let mut spans = vec![Span::raw(" ".repeat(usize::from(x)))];
    for (index, label) in controls.labels().iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw(GAP));
        }
        spans.push(Span::styled(*label, theme.button()));
    }
    Line::from(spans)
}

/// Playback state changes many times a second, so it is painted over the cached transcript.
pub(super) fn paint_playback(
    video: &Video,
    area: Rect,
    row: usize,
    scroll: usize,
    buffer: &mut Buffer,
) {
    let Some(areas) = button_areas(Controls::Video, area, row, scroll) else {
        return;
    };
    let [play, open] = areas[..] else {
        return;
    };
    if video.playing() {
        buffer.set_string(play.x, play.y, PAUSE, Style::default());
    }
    let status = video.status();
    let x = open.right() + GAP.len() as u16;
    if usize::from(x) + status.len() <= usize::from(area.right()) {
        let dim = Style::default().add_modifier(Modifier::DIM);
        buffer.set_string(x, open.y, status, dim);
    }
}

/// Clicking anywhere on the visible `picture` highlights and triggers the first button. The
/// picture's own cells are never restyled: their color carries the Kitty image ID.
#[derive(Clone, Copy)]
pub(super) struct Preview<'a> {
    pub id: u64,
    pub path: &'a Path,
    pub controls: Controls,
    pub picture: Option<Rect>,
}

impl Preview<'_> {
    pub fn register(self, area: Rect, row: usize, scroll: usize, mouse: &mut MouseLayer) {
        let action = |label| {
            MouseAction::Image(match label {
                PLAY => ImageAction::ToggleVideo(self.id),
                COPY => ImageAction::Copy(self.path.into()),
                _ => ImageAction::Open(self.path.into()),
            })
        };
        let labels = self.controls.labels();
        let areas = button_areas(self.controls, area, row, scroll);
        if let Some(picture) = self.picture {
            match &areas {
                Some(areas) => mouse.region(picture, areas[0], action(labels[0])),
                None => mouse.area(picture, action(labels[0])),
            }
        }
        for (area, label) in areas.into_iter().flatten().zip(labels) {
            mouse.button(area, action(label));
        }
    }
}

fn button_areas(controls: Controls, area: Rect, row: usize, scroll: usize) -> Option<Vec<Rect>> {
    let mut x = area.x + controls.start(area.width)?;
    let y = u16::try_from(row.checked_sub(scroll)?)
        .ok()
        .filter(|y| *y < area.height)?;
    Some(
        controls
            .labels()
            .iter()
            .map(|label| {
                let button = Rect::new(x, area.y + y, label.len() as u16, 1);
                x = button.right() + GAP.len() as u16;
                button
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_targets_match_the_painted_labels_and_follow_scrolling() {
        let area = Rect::new(3, 2, 40, 10);
        let painted = line(Controls::Image, area.width, Theme::for_terminal()).to_string();
        let path = PathBuf::from("/a.png");
        let mut mouse = MouseLayer::default();
        Preview {
            id: 1,
            path: &path,
            controls: Controls::Image,
            picture: None,
        }
        .register(area, 12, 5, &mut mouse);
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
        assert!(button_areas(Controls::Image, area, 4, 5).is_none());
        assert!(button_areas(Controls::Image, area, 15, 5).is_none());
        assert!(button_areas(Controls::Image, Rect::new(0, 0, 17, 10), 1, 0).is_none());
        assert_eq!(line(Controls::Image, 17, Theme::for_terminal()).width(), 0);
    }

    #[test]
    fn a_video_plays_from_its_picture_and_shows_pause_without_moving_the_buttons() {
        assert_eq!(PLAY.len(), PAUSE.len());
        let area = Rect::new(0, 0, 40, 10);
        let mut mouse = MouseLayer::default();
        Preview {
            id: 7,
            path: Path::new("/a.mp4"),
            controls: Controls::Video,
            picture: Some(Rect::new(10, 0, 20, 5)),
        }
        .register(area, 6, 0, &mut mouse);
        let toggle = Some(MouseAction::Image(ImageAction::ToggleVideo(7)));
        let [play, open] = button_areas(Controls::Video, area, 6, 0).unwrap()[..] else {
            panic!("two buttons");
        };
        assert_eq!(mouse.action_at(15, 2), toggle);
        assert_eq!(mouse.action_at(play.x, play.y), toggle);
        assert_eq!(
            mouse.action_at(open.x, open.y),
            Some(MouseAction::Image(ImageAction::Open("/a.mp4".into())))
        );
    }
}
