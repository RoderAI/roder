#![allow(dead_code)]

mod inspector;
mod parse;
pub(super) use inspector::TurnPatches;
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use serde_json::Value;

use super::super::Theme;
use super::ToolTimelineEntry;
use crate::syntax::{SyntaxTheme, highlight_code, language_for_path};

const MAX_PATCH_PREVIEW_LINES: usize = 80;
const LINE_NUMBER_WIDTH: usize = 4;

#[derive(Debug, Clone, Eq, PartialEq)]
pub(super) struct ToolDiffPreview {
    files: Vec<FileDiffPreview>,
}

impl ToolDiffPreview {
    pub(super) fn native_changes(&self) -> Vec<crate::app::surface::NativeFileChange> {
        self.files
            .iter()
            .map(|file| crate::app::surface::NativeFileChange {
                path: file.path.clone(),
                written: matches!(file.action, FileDiffAction::Added | FileDiffAction::Wrote),
                additions: file.additions,
                deletions: file.deletions,
            })
            .collect()
    }

    pub(super) fn live_patch(&self) -> (String, crate::app::NativeLivePatch) {
        let file = self.files.last().expect("patch preview has a file");
        let action = match file.action {
            FileDiffAction::Added => "Adding",
            FileDiffAction::Deleted => "Deleting",
            FileDiffAction::Edited => "Editing",
            FileDiffAction::Wrote => "Writing",
        };
        let name = file.path.rsplit(['/', '\\']).next().unwrap_or(&file.path);
        // Keep the ticker local to this file, but count the whole patch.
        let mut lines: Vec<_> = file
            .lines
            .iter()
            .rev()
            .filter_map(|line| {
                let sign = match line.kind {
                    DiffPreviewLineKind::Added => '+',
                    DiffPreviewLineKind::Removed => '-',
                    _ => return None,
                };
                Some(format!("{sign}{}", line.text))
            })
            .take(6)
            .collect();
        lines.reverse();
        (
            format!("{action} {name}"),
            crate::app::NativeLivePatch {
                additions: self.additions(),
                removals: self.deletions(),
                lines,
            },
        )
    }

    pub(super) fn title(&self) -> String {
        let additions = self.additions();
        let deletions = self.deletions();
        if let [file] = self.files.as_slice() {
            return format!(
                "{} {} ({})",
                file.action.label(),
                file.path,
                change_counts(additions, deletions)
            );
        }

        format!(
            "Edited {} files ({})",
            self.files.len(),
            change_counts(additions, deletions)
        )
    }

    pub(super) fn native_lines(&self, theme: Theme) -> Vec<(String, ratatui::style::Color)> {
        let mut lines = Vec::new();
        for file in &self.files {
            lines.push((file.path.clone(), theme.text));
            let start = file.lines.len().saturating_sub(MAX_PATCH_PREVIEW_LINES);
            if start > 0 {
                lines.push((format!("… {start} earlier lines"), theme.muted));
            }
            for line in &file.lines[start..] {
                let (prefix, color) = match line.kind {
                    DiffPreviewLineKind::Added => ("+", theme.diff_added),
                    DiffPreviewLineKind::Removed => ("−", theme.diff_removed),
                    DiffPreviewLineKind::Hunk => ("", theme.muted),
                    DiffPreviewLineKind::Context => (" ", theme.text),
                };
                if !line.text.is_empty() || !prefix.is_empty() {
                    lines.push((format!("{prefix} {}", line.text), color));
                }
            }
        }
        lines
    }

    fn additions(&self) -> usize {
        self.files.iter().map(|file| file.additions).sum()
    }

    fn deletions(&self) -> usize {
        self.files.iter().map(|file| file.deletions).sum()
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct FileDiffPreview {
    action: FileDiffAction,
    path: String,
    additions: usize,
    deletions: usize,
    lines: Vec<DiffPreviewLine>,
}

impl FileDiffPreview {
    fn new(action: FileDiffAction, path: impl Into<String>) -> Self {
        Self {
            action,
            path: path.into(),
            additions: 0,
            deletions: 0,
            lines: Vec::new(),
        }
    }

    fn push(&mut self, kind: DiffPreviewLineKind, text: impl Into<String>) {
        match kind {
            DiffPreviewLineKind::Added => self.additions += 1,
            DiffPreviewLineKind::Removed => self.deletions += 1,
            DiffPreviewLineKind::Context | DiffPreviewLineKind::Hunk => {}
        }
        self.lines.push(DiffPreviewLine {
            kind,
            text: text.into(),
        });
    }

    fn is_empty(&self) -> bool {
        self.path.trim().is_empty()
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum FileDiffAction {
    Added,
    Deleted,
    Edited,
    Wrote,
}

impl FileDiffAction {
    fn label(self) -> &'static str {
        match self {
            Self::Added => "Added",
            Self::Deleted => "Deleted",
            Self::Edited => "Edited",
            Self::Wrote => "Wrote",
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct DiffPreviewLine {
    kind: DiffPreviewLineKind,
    text: String,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum DiffPreviewLineKind {
    Context,
    Added,
    Removed,
    Hunk,
}

pub(super) fn tool_diff_preview(entry: &ToolTimelineEntry) -> Option<ToolDiffPreview> {
    preview_parser(&entry.name)?(&entry.arguments)
}

fn preview_parser(name: &str) -> Option<fn(&str) -> Option<ToolDiffPreview>> {
    match name.strip_prefix("functions.").unwrap_or(name) {
        "apply_patch" => Some(apply_patch_preview),
        "edit" => Some(edit_preview),
        "multi_edit" => Some(multi_edit_preview),
        "write_file" => Some(write_file_preview),
        _ => None,
    }
}

pub(super) fn tool_diff_preview_lines(
    preview: &ToolDiffPreview,
    theme: Theme,
    width: u16,
) -> Vec<Line<'static>> {
    render_diff_lines(preview, theme, width)
}

fn apply_patch_preview(arguments: &str) -> Option<ToolDiffPreview> {
    let patch = patch_argument(arguments)?;
    parse_patch_preview(patch.trim_end())
}

fn edit_preview(arguments: &str) -> Option<ToolDiffPreview> {
    let path = json_string_field(arguments, "path")?;
    let old = json_string_field(arguments, "old_string")?;
    let new = json_string_field(arguments, "new_string")?;
    Some(ToolDiffPreview {
        files: vec![edit_file_preview(path, &[(&old, &new)])],
    })
}

fn multi_edit_preview(arguments: &str) -> Option<ToolDiffPreview> {
    let value = serde_json::from_str::<Value>(arguments).ok()?;
    let path = value.get("path")?.as_str()?;
    let edits = value.get("edits")?.as_array()?;
    if edits.is_empty() {
        return None;
    }
    let mut pairs = Vec::with_capacity(edits.len());
    for edit in edits {
        pairs.push((
            edit.get("old_string")?.as_str()?,
            edit.get("new_string")?.as_str()?,
        ));
    }
    Some(ToolDiffPreview {
        files: vec![edit_file_preview(path.to_string(), &pairs)],
    })
}

fn write_file_preview(arguments: &str) -> Option<ToolDiffPreview> {
    let path = json_string_field(arguments, "path")?;
    let content = json_string_field(arguments, "content")?;
    let mut file = FileDiffPreview::new(FileDiffAction::Wrote, path);
    file.push(DiffPreviewLineKind::Hunk, String::new());
    push_added_lines(&mut file, &content);
    Some(ToolDiffPreview { files: vec![file] })
}

fn render_diff_lines(preview: &ToolDiffPreview, theme: Theme, width: u16) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for file in &preview.files {
        lines.push(file_header_line(file, theme, width));
        let language = language_for_path(std::path::Path::new(&file.path));

        let clipped_above = file.lines.len() + 1 > MAX_PATCH_PREVIEW_LINES;
        if clipped_above {
            lines.push(Line::from(vec![
                Span::styled("  ".to_string(), theme.diff_line_number()),
                Span::styled(
                    "diff preview clipped above; showing newest changes",
                    theme.muted().add_modifier(Modifier::ITALIC),
                ),
            ]));
        }

        let visible_body_lines = MAX_PATCH_PREVIEW_LINES
            .saturating_sub(if clipped_above { 2 } else { 1 })
            .min(file.lines.len());
        let first_visible_line = file.lines.len().saturating_sub(visible_body_lines);
        let (mut before_line, mut after_line) =
            line_numbers_before(&file.lines, first_visible_line);

        for diff_line in file.lines.iter().skip(first_visible_line) {
            lines.push(diff_line_row(
                diff_line,
                &mut before_line,
                &mut after_line,
                theme,
                language,
            ));
        }
    }

    lines
}

fn line_numbers_before(lines: &[DiffPreviewLine], visible_start: usize) -> (usize, usize) {
    let mut before_line = 1usize;
    let mut after_line = 1usize;
    for line in lines.iter().take(visible_start) {
        match line.kind {
            DiffPreviewLineKind::Context => {
                before_line += 1;
                after_line += 1;
            }
            DiffPreviewLineKind::Added => after_line += 1,
            DiffPreviewLineKind::Removed => before_line += 1,
            DiffPreviewLineKind::Hunk => {}
        }
    }
    (before_line, after_line)
}

fn file_header_line(file: &FileDiffPreview, theme: Theme, width: u16) -> Line<'static> {
    // Left-aligned: "  ▶ path"
    // Right-aligned: "+2 -1"
    let left_text = format!("  ▶ {}", file.path);
    let left_len = left_text.chars().count();

    // Format right-aligned count
    let add_str = format!("+{}", file.additions);
    let del_str = format!("-{}", file.deletions);
    let right_len = add_str.chars().count() + 1 + del_str.chars().count(); // "+2 -1"

    let pad_len = usize::from(width).saturating_sub(left_len + right_len);

    Line::from(vec![
        Span::styled("  ▶ ", theme.subtle()),
        Span::styled(
            file.path.clone(),
            Style::default().add_modifier(Modifier::BOLD),
        ),
        Span::styled(" ".repeat(pad_len), Style::default()),
        Span::styled(add_str, Style::default().fg(theme.diff_added)),
        Span::styled(" ", Style::default()),
        Span::styled(del_str, Style::default().fg(theme.diff_removed)),
    ])
}

fn diff_line_row(
    line: &DiffPreviewLine,
    before_line: &mut usize,
    after_line: &mut usize,
    theme: Theme,
    language: Option<crate::syntax::SyntaxLanguage>,
) -> Line<'static> {
    match line.kind {
        DiffPreviewLineKind::Hunk => Line::from(vec![
            Span::styled("     ".to_string(), theme.diff_line_number()),
            Span::styled("⋮".to_string(), theme.diff_line_number()),
            Span::styled(hunk_text(&line.text), theme.muted()),
        ]),
        DiffPreviewLineKind::Context => {
            let number = *before_line;
            *before_line += 1;
            *after_line += 1;
            let style = theme.text();
            diff_content_line(
                number,
                " ",
                &line.text,
                Style::default().fg(theme.diff_line_number),
                style,
                theme,
                language,
            )
        }
        DiffPreviewLineKind::Added => {
            let number = *after_line;
            *after_line += 1;
            let style = Style::default().fg(theme.text).bg(theme.diff_added_bg);
            let gutter_style = Style::default()
                .fg(theme.diff_line_number)
                .bg(theme.diff_added_bg);
            diff_content_line(
                number,
                "+",
                &line.text,
                gutter_style,
                style,
                theme,
                language,
            )
        }
        DiffPreviewLineKind::Removed => {
            let number = *before_line;
            *before_line += 1;
            let style = Style::default().fg(theme.text).bg(theme.diff_removed_bg);
            let gutter_style = Style::default()
                .fg(theme.diff_line_number)
                .bg(theme.diff_removed_bg);
            diff_content_line(
                number,
                "-",
                &line.text,
                gutter_style,
                style,
                theme,
                language,
            )
        }
    }
}

fn diff_content_line(
    number: usize,
    marker: &'static str,
    text: &str,
    gutter_style: Style,
    body_style: Style,
    theme: Theme,
    language: Option<crate::syntax::SyntaxLanguage>,
) -> Line<'static> {
    let mut spans = vec![
        Span::styled(
            format!(" {:>width$} ", number, width = LINE_NUMBER_WIDTH),
            gutter_style,
        ),
        Span::styled(marker.to_string(), body_style),
    ];
    spans.extend(highlight_code(
        text,
        language,
        syntax_theme_from_style(body_style, theme),
    ));
    Line::from(spans)
}

fn syntax_theme_from_style(style: Style, theme: Theme) -> SyntaxTheme {
    let base = theme.text;
    SyntaxTheme {
        base,
        keyword: theme.accent,
        string: theme.commentary,
        number: theme.commentary,
        comment: theme.muted,
        ty: theme.accent_soft,
        function: base,
        mac: theme.commentary,
        bg: style.bg,
    }
}

use parse::*;

#[test]
fn native_changes_distinguish_written_and_edited_files() {
    let preview = parse_patch_preview(
        "*** Begin Patch\n*** Add File: a.md\n+hello\n*** Update File: b.md\n@@\n-old\n+new\n*** End Patch",
    ).unwrap();
    let files = preview.native_changes();
    assert_eq!(files.len(), 2);
    assert!(files[0].written);
    assert_eq!(files[0].path, "a.md");
    assert_eq!((files[0].additions, files[0].deletions), (1, 0));
    assert!(!files[1].written);
    assert_eq!((files[1].additions, files[1].deletions), (1, 1));
}
