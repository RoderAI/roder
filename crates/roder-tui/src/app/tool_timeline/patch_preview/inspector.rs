use std::{collections::HashMap, sync::OnceLock};

use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::Rect,
    widgets::{Block, Borders, Clear, Paragraph},
};

use super::super::{TimelineItemKind, TimelineState, ToolTimelineStatus};
use super::*;
use crate::app::mouse_layer::{Dismiss, MenuList, MouseAction, MouseLayer};
use crate::app::{AppClient, NativePrompt, TuiApp, centered_rect};

fn starts_turn(item: &TimelineItemKind) -> bool {
    matches!(
        item,
        TimelineItemKind::User(_, _, NativePrompt::Submitted | NativePrompt::Saved(_))
    )
}

#[derive(Debug, Default)]
pub(in crate::app::tool_timeline) struct TurnPatches {
    preview: OnceLock<ToolDiffPreview>,
    cursor: Option<Cursor>,
}

#[derive(Debug, Default, Clone, Copy)]
struct Cursor {
    file: usize,
    line: Option<usize>,
    visible_lines: usize,
}

impl TurnPatches {
    pub(in crate::app::tool_timeline) fn invalidate(&mut self) {
        self.preview.take();
    }

    pub(in crate::app::tool_timeline) fn observe(&mut self, item: &TimelineItemKind) {
        if starts_turn(item) {
            *self = Self::default();
        } else if let TimelineItemKind::Tool(tool) = item
            && tool.status != ToolTimelineStatus::Running
            && preview_parser(&tool.entry.name).is_some()
        {
            self.invalidate();
        }
    }
}

impl<C: AppClient> TuiApp<C> {
    pub(in crate::app) fn open_live_diff(&mut self) {
        self.close_palette();
        self.timeline.patches.cursor = Some(Cursor::default());
    }
}

/// Keep the selected file centered while the list scrolls.
fn first_file(selected: usize, len: usize, height: usize) -> usize {
    selected
        .saturating_sub(height / 2)
        .min(len.saturating_sub(height))
}

impl TimelineState {
    // Aggregate the successful tool previews, not the worktree: unrelated edits
    // must not appear here, and successive edits to a path are separate hunks.
    fn turn_patches(&self) -> &ToolDiffPreview {
        self.patches.preview.get_or_init(|| {
            let first = self
                .items
                .iter()
                .rposition(|item| starts_turn(&item.kind))
                .map_or(0, |i| i + 1);
            let mut files: Vec<FileDiffPreview> = Vec::new();
            let mut indices = HashMap::<String, usize>::new();
            for item in &self.items[first..] {
                let TimelineItemKind::Tool(tool) = &item.kind else {
                    continue;
                };
                if tool.status != ToolTimelineStatus::Completed {
                    continue;
                }
                let Some(preview) = tool_diff_preview(&tool.entry) else {
                    continue;
                };
                for file in preview.files {
                    if let Some(&index) = indices.get(&file.path) {
                        let group = &mut files[index];
                        group.additions += file.additions;
                        group.deletions += file.deletions;
                        group.lines.extend(file.lines);
                    } else {
                        indices.insert(file.path.clone(), files.len());
                        files.push(file);
                    }
                }
            }
            ToolDiffPreview { files }
        })
    }

    pub(in crate::app) fn patch_summary(&self) -> Option<String> {
        let preview = self.turn_patches();
        let count = preview.files.len();
        (count > 0).then(|| {
            format!(
                "{count} file{} {}",
                if count == 1 { "" } else { "s" },
                change_counts(preview.additions(), preview.deletions())
            )
        })
    }

    pub(in crate::app) fn patches_open(&self) -> bool {
        self.patches.cursor.is_some()
    }

    pub(in crate::app) fn patch_key(&mut self, key: KeyCode) {
        let Some(mut cursor) = self.patches.cursor else {
            return;
        };
        let files = &self.turn_patches().files;
        let last = files.len().saturating_sub(1);
        cursor.file = cursor.file.min(last);
        match key {
            KeyCode::Esc | KeyCode::Left if cursor.line.is_some() => cursor.line = None,
            KeyCode::Char('q') | KeyCode::Esc => {
                self.patches.cursor = None;
                return;
            }
            KeyCode::Enter | KeyCode::Right if !files.is_empty() => cursor.line = Some(0),
            _ => {
                let end = if cursor.line.is_some() {
                    files.get(cursor.file).map_or(0, |file| {
                        file.lines.len().saturating_sub(cursor.visible_lines.max(1))
                    })
                } else {
                    last
                };
                let position = cursor.line.as_mut().unwrap_or(&mut cursor.file);
                *position = match key {
                    KeyCode::Up | KeyCode::Char('k') => position.saturating_sub(1),
                    KeyCode::Down | KeyCode::Char('j') => position.saturating_add(1),
                    KeyCode::PageDown => position.saturating_add(10),
                    KeyCode::PageUp => position.saturating_sub(10),
                    KeyCode::End => end,
                    KeyCode::Home => 0,
                    _ => *position,
                }
                .min(end);
            }
        }
        self.patches.cursor = Some(cursor);
    }

    pub(in crate::app) fn patch_position(&self) -> (usize, usize) {
        let len = self.turn_patches().files.len();
        let selected = self.patches.cursor.map_or(0, |cursor| cursor.file);
        (selected.min(len.saturating_sub(1)), len)
    }

    pub(in crate::app) fn select_patch(&mut self, index: usize) {
        if let Some(cursor) = self.patches.cursor.as_mut() {
            cursor.file = index;
        }
    }

    fn patch_rows(&self, theme: Theme, width: u16, height: usize) -> Vec<Line<'static>> {
        let Some(cursor) = self.patches.cursor else {
            return vec![];
        };
        let files = &self.turn_patches().files;
        if files.is_empty() {
            return vec![Line::styled(
                "No successful file edits this turn yet.",
                theme.muted(),
            )];
        }
        let selected = cursor.file.min(files.len() - 1);
        if let Some(offset) = cursor.line {
            let file = &files[selected];
            let mut rows = vec![file_header_line(file, theme, width)];
            let language = language_for_path(std::path::Path::new(&file.path));
            let height = height.saturating_sub(1);
            let start = offset.min(file.lines.len().saturating_sub(height));
            let (mut before, mut after) = line_numbers_before(&file.lines, start);
            for line in file.lines.iter().skip(start).take(height) {
                rows.push(diff_line_row(
                    line,
                    &mut before,
                    &mut after,
                    theme,
                    language,
                ));
            }
            return rows;
        }
        let start = first_file(selected, files.len(), height);
        files
            .iter()
            .enumerate()
            .skip(start)
            .take(height)
            .map(|(i, file)| {
                let mut row = file_header_line(file, theme, width);
                row.spans[0] = if i == selected {
                    Span::styled("  > ", theme.accent())
                } else {
                    Span::raw("    ")
                };
                row
            })
            .collect()
    }

    fn patch_title(&self) -> String {
        format!(" Turn edits {} ", self.patch_summary().unwrap_or_default())
    }

    pub(in crate::app) fn render_patches(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        theme: Theme,
        mouse: &mut MouseLayer,
    ) {
        let Some(mut cursor) = self.patches.cursor else {
            return;
        };
        let area = centered_rect(
            area,
            area.width.saturating_sub(4),
            area.height.saturating_sub(2),
        );
        let hint = if cursor.line.is_some() {
            " j/k scroll  Esc files  q close "
        } else {
            " j/k select  Enter inspect  Esc close "
        };
        let block = Block::default()
            .borders(if theme.borders_visible {
                Borders::ALL
            } else {
                Borders::NONE
            })
            .border_type(theme.border_type)
            .border_style(theme.dialog())
            .style(theme.dialog_surface())
            .title(Line::styled(self.patch_title(), theme.accent()))
            .title_bottom(Line::styled(hint, theme.subtle()));
        let body = block.inner(area);
        cursor.visible_lines = usize::from(body.height.saturating_sub(1));
        self.patches.cursor = Some(cursor);
        let rows = self.patch_rows(theme, body.width, body.height.into());
        frame.render_widget(Clear, area);
        frame.render_widget(Paragraph::new(rows).block(block), area);

        mouse.modal(
            frame,
            area,
            theme,
            format!("patches {}", cursor.line.is_some()),
            Dismiss::Outside(MouseAction::key(KeyCode::Char('q'))),
        );
        let hints = Rect::new(area.x, area.bottom().saturating_sub(1), area.width, 1);
        mouse.keys(
            frame.buffer_mut(),
            hints,
            &[
                ("Enter inspect", KeyCode::Enter),
                ("Esc files", KeyCode::Esc),
                ("q close", KeyCode::Char('q')),
                ("Esc close", KeyCode::Esc),
            ],
        );
        if cursor.line.is_none() {
            let (selected, len) = self.patch_position();
            let first = first_file(selected, len, body.height.into());
            mouse.list(body, MenuList::Patches, first, len, |_| 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{Event, KeyEvent, KeyModifiers};
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn turn_patches_merge_successful_edits_without_counting_replays() {
        let mut timeline = TimelineState::default();
        timeline.push_user("change files");
        timeline.record_tool_requested("patch".into(), ToolTimelineEntry::new("apply_patch", "*** Begin Patch\n*** Update File: a\n@@\n-old\n+new\n*** Add File: b\n+added\n*** End Patch"));
        assert_eq!(timeline.patch_summary(), None);
        timeline.record_tool_completed("patch", false, None);
        assert_eq!(timeline.patch_summary().as_deref(), Some("2 files +2 -1"));
        timeline.push_prompt("also edit a".into(), NativePrompt::Steer);
        for (id, failed) in [("bad", true), ("edit", false), ("edit", false)] {
            timeline.record_tool_requested(
                id.into(),
                ToolTimelineEntry::new(
                    "functions.edit",
                    r#"{"path":"a","old_string":"new","new_string":""}"#,
                ),
            );
            timeline.record_tool_completed(id, failed, None);
        }
        assert_eq!(timeline.patch_summary().as_deref(), Some("2 files +2 -2"));
        assert_eq!(timeline.turn_patches().files[0].deletions, 2);
        timeline.remove_tool("edit");
        assert_eq!(timeline.patch_summary().as_deref(), Some("2 files +2 -1"));
        timeline.push_user("new turn");
        assert_eq!(timeline.patch_summary(), None);
    }

    #[tokio::test]
    async fn patches_keep_inference_arguments_when_request_only_displays_path() {
        let mut app = crate::app::tests::test_app();
        app.timeline.push_user("exercise edits");
        for n in 0..2 {
            let id = format!("write-{n}");
            let args = serde_json::json!({"path":format!("fixture{n}.txt"), "content":format!("line {n}\n")});
            app.record_tool_requested_with_id(
                id.clone(),
                ToolTimelineEntry::new("write_file", args.to_string()),
            );
            let payload =
                roder_api::transcript::tool_display_payload(Some("write_file"), Some(&args), None);
            app.record_tool_requested_with_id(
                id.clone(),
                crate::app::turn_recording::tool_entry_from_display_payload(
                    Some("write_file".into()),
                    payload,
                ),
            );
            assert_eq!(app.timeline.turn_patches().files.len(), n);
            app.record_tool_completed(&id, false, None);
        }
        assert_eq!(
            app.timeline.patch_summary().as_deref(),
            Some("2 files +2 -0")
        );
        let files = &app.timeline.turn_patches().files;
        assert_eq!(files[0].path, "fixture0.txt");
        assert_eq!(files[1].lines.last().unwrap().text, "line 1");
    }

    #[tokio::test]
    async fn patches_slash_updates_while_open_and_scrolls_beyond_inline_limit() {
        let mut app = crate::app::tests::test_app();
        app.run_slash_command_invocation("patches".into(), String::new())
            .await;
        let mut terminal = Terminal::new(TestBackend::new(80, 16)).unwrap();
        let mut render = |app: &mut TuiApp<roder_app_server::LocalAppClient>| {
            terminal
                .draw(|frame| {
                    let area = frame.area();
                    app.render_overlays(frame, area, &mut MouseLayer::default());
                })
                .unwrap();
            terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
        };
        assert!(render(&mut app).contains("No successful file edits"));
        let content = (0..120).map(|n| format!("line{n}\n")).collect::<String>();
        app.timeline.record_tool_requested(
            "write".into(),
            ToolTimelineEntry::new(
                "write_file",
                serde_json::json!({"path":"a.txt", "content":content}).to_string(),
            ),
        );
        app.timeline.record_tool_completed("write", false, None);
        assert!(render(&mut app).contains("1 file +120 -0"));
        for (key, text) in [
            (KeyCode::Enter, "line0"),
            (KeyCode::End, "line119"),
            (KeyCode::Home, "line0"),
            (KeyCode::Esc, "a.txt"),
        ] {
            app.handle_input_event(Event::Key(KeyEvent::new(key, KeyModifiers::NONE)))
                .await;
            assert!(render(&mut app).contains(text));
        }
        app.handle_input_event(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)))
            .await;
        assert!(!app.timeline.patches_open());
    }
}
