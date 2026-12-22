use super::media::ImageAction;
use super::*;

pub(in crate::app) fn rect_contains(area: Rect, column: u16, row: u16) -> bool {
    row >= area.y
        && row < area.y.saturating_add(area.height)
        && column >= area.x
        && column < area.x.saturating_add(area.width)
}

pub(in crate::app) fn selectable_lines_from_text(
    text: &Text<'_>,
    area: Rect,
    scroll: u16,
) -> Vec<SelectableLine> {
    rendered_selectable_rows(text, area, scroll)
        .into_iter()
        .map(|row| SelectableLine {
            row: row.row,
            text: row.text,
        })
        .collect()
}

pub(in crate::app) fn highlight_selection(
    text: Text<'static>,
    area: Rect,
    scroll: u16,
    selection: &MouseSelection,
    theme: Theme,
) -> Text<'static> {
    let range = normalized_selection(selection);
    let render_height = scroll.saturating_add(area.height);
    let rows = rendered_text_rows(&text, area.width, render_height, 0);
    let lines = rows
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let row_number = u16::try_from(index).unwrap_or(u16::MAX);
            let screen_row = area.y.saturating_add(row_number.saturating_sub(scroll));
            if row_number < scroll || row_number >= scroll.saturating_add(area.height) {
                return row.into_line(None, theme);
            }
            let selected = selection_columns_for_row(screen_row, &row.text(), range);
            row.into_line(selected, theme)
        })
        .collect::<Vec<_>>();
    Text::from(lines)
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(in crate::app) struct RenderedSelectableRow {
    pub(in crate::app) row: u16,
    pub(in crate::app) text: String,
    pub(in crate::app) cells: Vec<RenderedCell>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(in crate::app) struct RenderedCell {
    pub(in crate::app) symbol: String,
    pub(in crate::app) style: Style,
}

impl RenderedSelectableRow {
    pub(in crate::app) fn into_line(
        self,
        selected: Option<(usize, usize)>,
        theme: Theme,
    ) -> Line<'static> {
        let spans = self
            .cells
            .into_iter()
            .enumerate()
            .map(|(index, cell)| {
                let style = if selected.is_some_and(|(start, end)| (start..end).contains(&index)) {
                    theme.selected()
                } else {
                    cell.style
                };
                Span::styled(cell.symbol, style)
            })
            .collect::<Vec<_>>();
        Line::from(spans)
    }

    pub(in crate::app) fn text(&self) -> String {
        self.cells.iter().map(|cell| cell.symbol.as_str()).collect()
    }
}

pub(in crate::app) fn rendered_selectable_rows(
    text: &Text<'_>,
    area: Rect,
    scroll: u16,
) -> Vec<RenderedSelectableRow> {
    if area.is_empty() {
        return Vec::new();
    }

    rendered_text_rows(text, area.width, area.height, scroll)
        .into_iter()
        .enumerate()
        .filter_map(|(offset, mut row)| {
            (!row.text.trim().is_empty()).then(|| {
                row.row = area
                    .y
                    .saturating_add(u16::try_from(offset).unwrap_or(u16::MAX));
                row
            })
        })
        .collect()
}

pub(in crate::app) fn rendered_text_rows(
    text: &Text<'_>,
    width: u16,
    height: u16,
    scroll: u16,
) -> Vec<RenderedSelectableRow> {
    if width == 0 || height == 0 {
        return Vec::new();
    }

    let render_area = Rect::new(0, 0, width, height);
    let mut buffer = Buffer::empty(render_area);
    Paragraph::new(text.clone())
        .scroll((scroll, 0))
        .wrap(Wrap { trim: false })
        .render(render_area, &mut buffer);

    (0..height)
        .map(|row| {
            let cells = buffer_row_cells(&buffer, row);
            let text = cells.iter().map(|cell| cell.symbol.as_str()).collect();
            RenderedSelectableRow { row, text, cells }
        })
        .collect()
}

pub(in crate::app) fn buffer_row_cells(buffer: &Buffer, row: u16) -> Vec<RenderedCell> {
    let mut cells = (0..buffer.area.width)
        .map(|column| {
            let cell = &buffer[(column, row)];
            RenderedCell {
                symbol: cell.symbol().to_string(),
                style: cell.style(),
            }
        })
        .collect::<Vec<_>>();
    while cells.last().is_some_and(|cell| cell.symbol == " ") {
        cells.pop();
    }
    cells
}

pub(in crate::app) fn selected_text(
    lines: &[SelectableLine],
    selection: &MouseSelection,
) -> Option<String> {
    let range = normalized_selection(selection);
    let selected = lines
        .iter()
        .filter_map(|line| {
            let (start, end) = selection_columns_for_row(line.row, &line.text, range)?;
            Some(slice_chars(&line.text, start, end).trim_end().to_string())
        })
        .collect::<Vec<_>>();
    let text = selected.join("\n");
    (!text.trim().is_empty()).then_some(text)
}

pub(in crate::app) fn normalized_selection(
    selection: &MouseSelection,
) -> (SelectionPoint, SelectionPoint) {
    let a = selection.anchor;
    let b = selection.cursor;
    if (b.row, b.column) < (a.row, a.column) {
        (b, a)
    } else {
        (a, b)
    }
}

pub(in crate::app) fn selection_columns_for_row(
    row: u16,
    text: &str,
    (start, end): (SelectionPoint, SelectionPoint),
) -> Option<(usize, usize)> {
    if row < start.row || row > end.row {
        return None;
    }
    let len = text.chars().count();
    let from = if row == start.row {
        usize::from(start.column).min(len)
    } else {
        0
    };
    let to = if row == end.row {
        usize::from(end.column).saturating_add(1).min(len)
    } else {
        len
    };
    (from < to).then_some((from, to))
}

pub(in crate::app) fn slice_chars(text: &str, start: usize, end: usize) -> String {
    text.chars()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect()
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) fn handle_mouse(&mut self, mouse: MouseEvent) {
        if self.timeline.patches_open() {
            match mouse.kind {
                MouseEventKind::ScrollUp => self.timeline.patch_key(KeyCode::Up),
                MouseEventKind::ScrollDown => self.timeline.patch_key(KeyCode::Down),
                _ => {}
            }
            return;
        }
        if self.agent_activity.is_open() {
            return;
        }
        self.update_context_counter_hover(&mouse);
        self.update_queued_prompt_button_hover(&mouse);
        if let Some(modal) = self.tool_detail_modal.as_mut() {
            modal.handle_mouse(mouse);
            return;
        }
        if self.confirm_dialog.is_some() || self.show_provider_popup {
            return;
        }
        if self.handle_image_attachment_mouse(mouse) {
            return;
        }
        if self.handle_queued_prompt_mouse(mouse) {
            return;
        }
        if self.handle_plan_counter_mouse(mouse) {
            return;
        }
        if self.handle_image_preview_mouse(mouse) {
            return;
        }
        if self.handle_transcript_link(mouse, browser::open_url_detached) {
            return;
        }
        // Give an in-progress text selection first chance to handle drag/up,
        // but let fresh clicks hit interactive timeline rows before the
        // transcript selection layer. Otherwise selectable transcript text
        // swallows tool-row clicks and prevents the tool detail modal from
        // opening.
        if self.mouse_selection.is_some() && self.handle_mouse_selection(mouse) {
            return;
        }
        if self.timeline.handle_mouse(mouse) {
            if matches!(mouse.kind, MouseEventKind::ScrollUp) {
                self.load_older_resume_history_if_needed();
            }
            if let Some(detail) = self.timeline.take_requested_detail() {
                self.tool_detail_modal = Some(ToolDetailModal::new(detail, self.scroll_settings));
                self.push_event("tool detail opened".to_string());
                return;
            }
            self.push_event("timeline selected".to_string());
            return;
        }
        let _ = self.handle_mouse_selection(mouse);
    }

    pub(in crate::app) fn handle_transcript_link(
        &mut self,
        mouse: MouseEvent,
        open: impl FnOnce(&str) -> anyhow::Result<()>,
    ) -> bool {
        if !self.transcript_unobscured() {
            return false;
        }
        let Some(url) = self.transcript_links.clicked(self.command_key.apply(mouse)) else {
            return false;
        };
        self.mouse_selection = None;
        if let Err(error) = open(&url) {
            self.push_event(format!("{error}"));
        }
        true
    }

    fn handle_image_preview_mouse(&mut self, mouse: MouseEvent) -> bool {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left))
            || !self.transcript_unobscured()
        {
            return false;
        }
        let Some(action) = self.timeline.image_action_at(mouse.column, mouse.row) else {
            return false;
        };
        self.mouse_selection = None;
        match action {
            ImageAction::Open(path) => {
                // An absolute path cannot be mistaken for a command-line option.
                let opened = std::path::absolute(&path)
                    .map_err(anyhow::Error::from)
                    .and_then(|path| browser::open_url_detached(&path.to_string_lossy()));
                if let Err(error) = opened {
                    self.push_event(format!("Could not open image: {error}"));
                }
            }
            ImageAction::Copy(path) => self.start_image_copy(path),
        }
        true
    }

    pub(in crate::app) fn handle_image_attachment_mouse(&mut self, mouse: MouseEvent) -> bool {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return false;
        }
        let Some(button) = self
            .last_image_attachment_remove_buttons
            .iter()
            .find(|button| rect_contains(button.area, mouse.column, mouse.row))
            .copied()
        else {
            return false;
        };
        if button.index >= self.image_attachments.len() {
            return false;
        }
        let attachment = self.image_attachments.remove(button.index);
        self.last_image_attachment_remove_buttons.clear();
        self.push_event(format!("detached image {}", attachment.label()));
        true
    }

    pub(in crate::app) fn update_queued_prompt_button_hover(&mut self, mouse: &MouseEvent) {
        self.hovered_queued_prompt_button = self
            .last_queued_prompt_buttons
            .iter()
            .find(|button| rect_contains(button.area, mouse.column, mouse.row))
            .map(|button| (button.index, button.action));
    }

    pub(in crate::app) fn handle_queued_prompt_mouse(&mut self, mouse: MouseEvent) -> bool {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return false;
        }
        let Some(button) = self
            .last_queued_prompt_buttons
            .iter()
            .find(|button| rect_contains(button.area, mouse.column, mouse.row))
            .copied()
        else {
            return false;
        };
        match button.action {
            QueuedPromptAction::Edit => {
                self.edit_queued_prompt_by_index(button.index);
            }
            QueuedPromptAction::Delete => {
                self.delete_queued_prompt(button.index);
            }
            QueuedPromptAction::Steer => {
                self.steer_queued_prompt(button.index);
            }
        }
        true
    }

    pub(in crate::app) fn handle_plan_counter_mouse(&mut self, mouse: MouseEvent) -> bool {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return false;
        }
        let Some(area) = self.last_plan_counter_area else {
            return false;
        };
        if !rect_contains(area, mouse.column, mouse.row) {
            return false;
        }
        self.toggle_plan_panel();
        true
    }

    pub(in crate::app) fn handle_mouse_selection(&mut self, mouse: MouseEvent) -> bool {
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let Some(point) = self.selection_point(mouse) else {
                    return false;
                };
                self.mouse_selection = Some(MouseSelection {
                    anchor: point,
                    cursor: point,
                    dragging: false,
                });
                true
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(point) = self.selection_point(mouse)
                    && let Some(selection) = self.mouse_selection.as_mut()
                {
                    selection.cursor = point;
                    selection.dragging = true;
                    return true;
                }
                self.mouse_selection.is_some()
            }
            MouseEventKind::Up(MouseButton::Left) => {
                let Some(mut selection) = self.mouse_selection.take() else {
                    return false;
                };
                if let Some(point) = self.selection_point(mouse) {
                    selection.cursor = point;
                }
                if !selection.dragging {
                    return true;
                }
                let Some(text) = selected_text(&self.selectable_lines, &selection) else {
                    return true;
                };
                self.start_clipboard_copy(text);
                true
            }
            _ => false,
        }
    }

    pub(in crate::app) fn selection_point(&self, mouse: MouseEvent) -> Option<SelectionPoint> {
        self.selectable_lines
            .iter()
            .find(|line| line.row == mouse.row)
            .map(|line| SelectionPoint {
                row: mouse.row,
                column: mouse.column.min(line.text.chars().count() as u16),
            })
    }

    pub(in crate::app) fn update_context_counter_hover(&mut self, mouse: &MouseEvent) {
        if !matches!(
            mouse.kind,
            MouseEventKind::Moved
                | MouseEventKind::Down(_)
                | MouseEventKind::Up(_)
                | MouseEventKind::Drag(_)
                | MouseEventKind::ScrollDown
                | MouseEventKind::ScrollUp
                | MouseEventKind::ScrollLeft
                | MouseEventKind::ScrollRight
        ) {
            return;
        }
        self.context_counter_hovered = self.context_window_counter().is_some_and(|counter| {
            counter.hit_test(self.last_frame_size.width, mouse.row, mouse.column)
        });
    }
}
