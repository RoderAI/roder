//! Shared mouse support for buttons, menus and dialogs.
//!
//! Renderers register what they just painted, so click areas are rebuilt every frame and cannot
//! drift from the screen. The last target registered at a position wins, as with painting, and
//! [`MouseLayer::modal`] drops everything beneath a dialog.
//!
//! To add mouse support to a surface, pass it the layer and call [`MouseLayer::modal`],
//! [`MouseLayer::list`], [`MouseLayer::keys`] or [`MouseLayer::button`] after painting. New
//! behavior belongs in [`MouseAction`] and its handler in `mouse_actions.rs`.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Position, Rect},
    text::{Line, Text},
    widgets::Paragraph,
};

use super::{ConfirmDialog, QueuedPromptAction, Theme, media::ImageAction, rendered_text_rows};
use crate::roadmap::RoadmapPaneFocus;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum MenuList {
    Palette,
    Provider,
    UserInput,
    Slash,
    Mention,
    Inline,
    Agents,
    Workflows,
    WorkflowDetail,
    Plugins,
    Review,
    Patches,
}

impl MenuList {
    /// Menus where the pointer moves the selection. The others show details for the selection, or
    /// scroll around it, so there the pointer only tints the row.
    pub(super) fn selects_on_hover(self) -> bool {
        !matches!(
            self,
            Self::WorkflowDetail | Self::Plugins | Self::Review | Self::Patches
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum MouseAction {
    /// Press the shortcut that a painted hint describes.
    Key(KeyEvent),
    Row(MenuList, usize),
    /// Carries its dialog so a click can never answer a different one.
    Confirm {
        dialog: ConfirmDialog,
        yes: bool,
    },
    UserInput(KeyCode),
    ToggleFinding(usize),
    OpenMenu,
    OpenModels,
    OpenReasoning,
    CloseMenu,
    ShowShortcuts,
    CloseShortcuts,
    OpenAgents,
    TogglePlan,
    Interrupt,
    Image(ImageAction),
    DetachImage(usize),
    QueuedPrompt(usize, QueuedPromptAction),
    RoadmapPane(RoadmapPaneFocus),
}

impl MouseAction {
    pub(super) fn key(code: KeyCode) -> Self {
        Self::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    pub(super) fn ctrl(ch: char) -> Self {
        Self::Key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL))
    }
}

/// How the mouse closes a dialog.
pub(super) enum Dismiss {
    /// Only its own buttons: the answer matters.
    Never,
    /// A close button. For dialogs holding typed text that a stray click should not lose.
    Button(MouseAction),
    /// A close button, or a click anywhere outside.
    Outside(MouseAction),
}

#[derive(Clone, Copy)]
enum Hover {
    None,
    Button(Rect),
    Row(Rect),
}

struct Target {
    area: Rect,
    action: Option<MouseAction>,
    hover: Hover,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum MouseOutcome {
    Activate(MouseAction),
    Hover(MenuList, usize),
    Scroll(MenuList),
    /// The wheel moved over a dialog that has no list.
    ScrollModal,
    Consumed,
    /// Nothing registered here; the transcript may handle it.
    Pass,
}

#[derive(Default)]
pub(super) struct MouseLayer {
    targets: Vec<Target>,
    pointer: Option<Position>,
    pressed: Option<MouseAction>,
    modal: Option<String>,
    previous_modal: Option<String>,
    modal_list: Option<MenuList>,
}

impl MouseLayer {
    pub(super) fn begin_frame(&mut self) {
        self.targets.clear();
        self.modal_list = None;
        self.previous_modal = self.modal.take();
    }

    /// Paint the hover highlight once every widget is in the buffer.
    pub(super) fn end_frame(&mut self, buffer: &mut Buffer, theme: Theme) {
        if self.modal != self.previous_modal {
            // A press on the old screen must not activate a dialog that appeared under it.
            self.pressed = None;
        }
        match self
            .pointer
            .and_then(|at| self.hit(at))
            .map(|hit| hit.hover)
        {
            Some(Hover::Button(area)) => buffer.set_style(area, theme.button_hovered()),
            Some(Hover::Row(area)) => buffer.set_style(area, theme.row_hovered()),
            Some(Hover::None) | None => {}
        }
    }

    pub(super) fn button(&mut self, area: Rect, action: MouseAction) {
        self.region(area, area, action);
    }

    /// A target whose highlight is elsewhere, such as an image and its Open button.
    pub(super) fn region(&mut self, area: Rect, highlight: Rect, action: MouseAction) {
        self.push(area, Some(action), Hover::Button(highlight));
    }

    /// A clickable area with no highlight of its own.
    pub(super) fn area(&mut self, area: Rect, action: MouseAction) {
        self.push(area, Some(action), Hover::None);
    }

    /// Start a dialog painted at `area`. `id` identifies it across frames.
    pub(super) fn modal(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        theme: Theme,
        id: impl Into<String>,
        dismiss: Dismiss,
    ) {
        self.targets.clear();
        self.modal_list = None;
        self.modal = Some(id.into());
        if let Dismiss::Outside(action) = &dismiss {
            self.area(frame.area(), action.clone());
        }
        self.push(area, None, Hover::None);
        if let Dismiss::Outside(action) | Dismiss::Button(action) = dismiss
            && area.width >= 12
            && area.height > 0
        {
            // Up to the corner, so no letter of a long title is left beside it.
            let close = Rect::new(area.right() - 4, area.y, 3, 1);
            frame.render_widget(Paragraph::new(" × ").style(theme.muted()), close);
            self.button(close, action);
        }
    }

    /// Register list rows from `first`, stopping at the first that does not fit, as `List` does.
    pub(super) fn list(
        &mut self,
        area: Rect,
        list: MenuList,
        first: usize,
        len: usize,
        height: impl Fn(usize) -> u16,
    ) {
        if self.modal.is_some() {
            self.modal_list = Some(list);
        }
        let mut y = area.y;
        for index in first..len {
            let height = height(index);
            if y.saturating_add(height) > area.bottom() {
                break;
            }
            self.row(Rect::new(area.x, y, area.width, height), list, index);
            y += height;
        }
    }

    pub(super) fn row(&mut self, area: Rect, list: MenuList, index: usize) {
        let hover = if list.selects_on_hover() {
            Hover::None
        } else {
            Hover::Row(area)
        };
        self.push(area, Some(MouseAction::Row(list, index)), hover);
    }

    pub(super) fn queue_row(&mut self, area: Rect, index: usize) {
        let action = MouseAction::QueuedPrompt(index, QueuedPromptAction::Pick);
        self.push(area, Some(action), Hover::Row(area));
    }

    pub(super) fn queue_row_pressed(&self) -> bool {
        matches!(
            self.pressed,
            Some(MouseAction::QueuedPrompt(_, QueuedPromptAction::Pick))
        )
    }

    /// The queued prompt under the pointer, on its text or its buttons.
    pub(super) fn queue_row_at_pointer(&self) -> Option<usize> {
        match self.hit(self.pointer?)?.action {
            Some(MouseAction::QueuedPrompt(index, _)) => Some(index),
            _ => None,
        }
    }

    /// Make painted key hints clickable. Hints that were cut off or not shown are skipped.
    pub(super) fn keys(&mut self, buffer: &Buffer, area: Rect, hints: &[(&str, KeyCode)]) {
        for (text, code) in hints {
            self.label(buffer, area, text, MouseAction::key(*code));
        }
    }

    /// Make the last whole-word occurrence of `text` in `area` a button. Keep `area` to rows
    /// Roder writes itself, so tool or model text cannot pose as a button.
    pub(super) fn label(&mut self, buffer: &Buffer, area: Rect, text: &str, action: MouseAction) {
        if let Some(found) = find_text(buffer, area, text) {
            self.button(found, action);
        }
    }

    pub(super) fn modal_open(&self) -> bool {
        self.modal.is_some()
    }

    pub(super) fn clear_pointer(&mut self) {
        self.pointer = None;
        self.pressed = None;
    }

    /// Buttons act when released over the target that was pressed, so sliding off cancels.
    pub(super) fn handle(&mut self, mouse: MouseEvent) -> MouseOutcome {
        let at = Position::new(mouse.column, mouse.row);
        self.pointer = Some(at);
        let modal = self.modal.is_some();
        let otherwise = if modal {
            MouseOutcome::Consumed
        } else {
            MouseOutcome::Pass
        };
        let action = self.hit(at).and_then(|hit| hit.action.clone());
        match mouse.kind {
            MouseEventKind::Moved => match action {
                Some(MouseAction::Row(list, index)) => MouseOutcome::Hover(list, index),
                _ => otherwise,
            },
            MouseEventKind::Down(MouseButton::Left) => {
                self.pressed = action;
                if self.pressed.is_some() {
                    MouseOutcome::Consumed
                } else {
                    otherwise
                }
            }
            MouseEventKind::Drag(MouseButton::Left) if self.pressed.is_some() => {
                MouseOutcome::Consumed
            }
            MouseEventKind::Up(MouseButton::Left) => match self.pressed.take() {
                Some(pressed) if action.as_ref() == Some(&pressed) => {
                    MouseOutcome::Activate(pressed)
                }
                Some(_) => MouseOutcome::Consumed,
                None => otherwise,
            },
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => match action {
                Some(MouseAction::Row(list, _)) => MouseOutcome::Scroll(list),
                _ if modal => self
                    .modal_list
                    .map_or(MouseOutcome::ScrollModal, MouseOutcome::Scroll),
                _ => MouseOutcome::Pass,
            },
            _ => otherwise,
        }
    }

    fn push(&mut self, area: Rect, action: Option<MouseAction>, hover: Hover) {
        if !area.is_empty() {
            self.targets.push(Target {
                area,
                action,
                hover,
            });
        }
    }

    fn hit(&self, at: Position) -> Option<&Target> {
        self.targets
            .iter()
            .rev()
            .find(|target| target.area.contains(at))
    }

    #[cfg(test)]
    pub(super) fn action_at(&self, column: u16, row: u16) -> Option<MouseAction> {
        self.hit(Position::new(column, row))
            .and_then(|hit| hit.action.clone())
    }

    /// Center of the topmost target with this action.
    #[cfg(test)]
    pub(super) fn position_of(&self, action: &MouseAction) -> Option<Position> {
        self.targets
            .iter()
            .rev()
            .find(|target| target.action.as_ref() == Some(action))
            .map(|target| {
                Position::new(
                    target.area.x + target.area.width / 2,
                    target.area.y + target.area.height / 2,
                )
            })
    }
}

pub(super) fn find_text(buffer: &Buffer, area: Rect, text: &str) -> Option<Rect> {
    let area = area.intersection(buffer.area);
    for y in (area.top()..area.bottom()).rev() {
        for start in (area.left()..area.right()).rev() {
            let word_before = start > area.left()
                && buffer[(start - 1, y)]
                    .symbol()
                    .starts_with(char::is_alphanumeric);
            if word_before {
                continue;
            }
            let mut rest = text;
            let mut x = start;
            while !rest.is_empty() && x < area.right() {
                let symbol = buffer[(x, y)].symbol();
                let Some(next) = rest.strip_prefix(symbol).filter(|_| !symbol.is_empty()) else {
                    break;
                };
                rest = next;
                x += 1;
            }
            if rest.is_empty() && x > start {
                return Some(Rect::new(start, y, x - start, 1));
            }
        }
    }
    None
}

/// Rows one line takes in a wrapping `Paragraph`.
pub(super) fn wrapped_rows(line: &Line<'_>, width: u16) -> u16 {
    let limit = (line.width() / usize::from(width.max(1)) * 2 + 2).min(64) as u16;
    rendered_text_rows(&Text::from(line.clone()), width, limit, 0)
        .iter()
        .rposition(|row| !row.text.trim().is_empty())
        .map_or(1, |last| last as u16 + 1)
}

#[cfg(test)]
#[path = "mouse_layer_tests.rs"]
mod tests;
