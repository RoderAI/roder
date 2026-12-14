use serde_json::Value;

use super::{DiffPreviewLineKind, FileDiffAction, FileDiffPreview, ToolDiffPreview};

pub(super) fn hunk_text(text: &str) -> String {
    if text.trim().is_empty() {
        String::new()
    } else {
        format!(" {}", text.trim())
    }
}

pub(super) fn edit_file_preview(path: String, edits: &[(&str, &str)]) -> FileDiffPreview {
    let mut file = FileDiffPreview::new(FileDiffAction::Edited, path);
    for (old, new) in edits {
        file.push(DiffPreviewLineKind::Hunk, String::new());
        push_removed_lines(&mut file, old);
        push_added_lines(&mut file, new);
    }
    file
}

fn push_removed_lines(file: &mut FileDiffPreview, text: &str) {
    if text.is_empty() {
        return;
    }
    for line in text.lines() {
        file.push(DiffPreviewLineKind::Removed, line);
    }
}

pub(super) fn push_added_lines(file: &mut FileDiffPreview, text: &str) {
    if text.is_empty() {
        file.push(DiffPreviewLineKind::Added, String::new());
        return;
    }
    for line in text.lines() {
        file.push(DiffPreviewLineKind::Added, line);
    }
}

pub(super) fn parse_patch_preview(patch: &str) -> Option<ToolDiffPreview> {
    if patch.trim().is_empty() {
        return None;
    }

    let mut files = Vec::new();
    let mut current: Option<FileDiffPreview> = None;

    for line in patch.lines() {
        if line == "*** Begin Patch" || line == "*** End Patch" {
            continue;
        }

        if let Some(path) = line.strip_prefix("*** Add File: ") {
            push_current_file(&mut files, &mut current);
            current = Some(FileDiffPreview::new(FileDiffAction::Added, path));
            continue;
        }
        if let Some(path) = line.strip_prefix("*** Delete File: ") {
            push_current_file(&mut files, &mut current);
            current = Some(FileDiffPreview::new(FileDiffAction::Deleted, path));
            continue;
        }
        if let Some(path) = line
            .strip_prefix("*** Update File: ")
            .or_else(|| line.strip_prefix("*** Edit File: "))
        {
            push_current_file(&mut files, &mut current);
            current = Some(FileDiffPreview::new(FileDiffAction::Edited, path));
            continue;
        }
        if let Some(path) = line.strip_prefix("*** Write File: ") {
            push_current_file(&mut files, &mut current);
            current = Some(FileDiffPreview::new(FileDiffAction::Wrote, path));
            continue;
        }
        if let Some(path) = line.strip_prefix("*** Move to: ") {
            if let Some(file) = current.as_mut() {
                file.path = format!("{} -> {path}", file.path);
            }
            continue;
        }

        let Some(file) = current.as_mut() else {
            continue;
        };
        if let Some(hunk) = line.strip_prefix("@@") {
            file.push(DiffPreviewLineKind::Hunk, hunk.trim().to_string());
        } else if let Some(text) = line.strip_prefix('+') {
            file.push(DiffPreviewLineKind::Added, text);
        } else if let Some(text) = line.strip_prefix('-') {
            file.push(DiffPreviewLineKind::Removed, text);
        } else if let Some(context) = line.strip_prefix(' ') {
            file.push(DiffPreviewLineKind::Context, context);
        }
    }
    push_current_file(&mut files, &mut current);

    if files.is_empty() {
        None
    } else {
        Some(ToolDiffPreview { files })
    }
}

fn push_current_file(files: &mut Vec<FileDiffPreview>, current: &mut Option<FileDiffPreview>) {
    if let Some(file) = current.take()
        && !file.is_empty()
    {
        files.push(file);
    }
}

pub(super) fn change_counts(additions: usize, deletions: usize) -> String {
    format!("+{additions} -{deletions}")
}

pub(super) fn json_string_field(arguments: &str, field: &str) -> Option<String> {
    serde_json::from_str::<Value>(arguments)
        .ok()
        .and_then(|value| value.get(field).and_then(Value::as_str).map(str::to_string))
        .or_else(|| partial_json_string_field(arguments, field))
}

pub(super) fn patch_argument(arguments: &str) -> Option<String> {
    let input = arguments.trim_start();
    if input.starts_with("*** Begin Patch") {
        return Some(input.to_owned());
    }
    json_string_field(input, "patch")
}

fn partial_json_string_field(input: &str, field: &str) -> Option<String> {
    let key = format!("\"{field}\"");
    let key_start = input.find(&key)?;
    let after_key = &input[key_start + key.len()..];
    let colon = after_key.find(':')?;
    let after_colon = after_key[colon + 1..].trim_start();
    let mut chars = after_colon.chars();
    if chars.next()? != '"' {
        return None;
    }

    let mut out = String::new();
    let mut escaped = false;
    for ch in chars {
        if escaped {
            match ch {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'u' => {}
                other => out.push(other),
            }
            escaped = false;
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '"' => return Some(out),
            other => out.push(other),
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_partial_patch_argument_while_json_streams() {
        let patch = partial_json_string_field(
            "{\"patch\":\"*** Begin Patch\\n*** Update File: src/lib.rs\\n@@\\n-old\\n+new",
            "patch",
        )
        .unwrap();

        assert!(patch.contains("*** Update File: src/lib.rs"));
        assert!(patch.contains("-old"));
        assert!(patch.contains("+new"));
    }

    #[test]
    fn parses_apply_patch_into_file_preview() {
        let preview = parse_patch_preview(
            "*** Begin Patch\n*** Update File: src/lib.rs\n@@\n old\n-new\n+newer\n*** End Patch",
        )
        .unwrap();

        assert_eq!(preview.title(), "Edited src/lib.rs (+1 -1)");
        assert_eq!(preview.files[0].lines.len(), 4);
    }

    #[test]
    fn parses_apply_patch_file_header_before_hunk_streams() {
        let preview = parse_patch_preview("*** Begin Patch\n*** Update File: src/lib.rs").unwrap();

        assert_eq!(preview.title(), "Edited src/lib.rs (+0 -0)");
        assert!(preview.files[0].lines.is_empty());
    }
}
