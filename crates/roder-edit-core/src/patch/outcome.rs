use crate::hunks::{EditHunk, HunkDiffLine, HunkDiffLineKind};
use memchr::{memchr_iter, memchr2};
use serde::{Deserialize, Serialize};
use similar::{ChangeTag, TextDiff};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchFileChange {
    pub path: String,
    pub kind: char,
    pub old_content: Option<String>,
    pub new_content: Option<String>,
    pub move_from: Option<String>,
    pub overwritten_move_content: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchOutcome {
    pub summary: String,
    pub changes: Vec<PatchFileChange>,
    /// False when a failed write or unreadable preimage makes the delta uncertain.
    pub exact: bool,
}

impl Default for PatchOutcome {
    fn default() -> Self {
        Self {
            summary: String::new(),
            changes: Vec::new(),
            exact: true,
        }
    }
}

impl PatchOutcome {
    pub fn finish(mut self) -> Self {
        self.summary = super::patch_summary(
            &self
                .changes
                .iter()
                .map(|change| (change.kind, change.path.clone()))
                .collect::<Vec<_>>(),
        );
        self
    }

    pub fn hunks(&self) -> Vec<EditHunk> {
        self.hunks_with_max_diff_lines(usize::MAX)
    }

    /// Limit the preview rows per file without limiting the exact reverse patch.
    pub fn hunks_with_max_diff_lines(&self, max_diff_lines: usize) -> Vec<EditHunk> {
        self.changes
            .iter()
            .enumerate()
            .map(|(index, change)| {
                let old = change.old_content.as_deref().unwrap_or_default();
                let new = change.new_content.as_deref().unwrap_or_default();
                let old_lines = line_count(old);
                let new_lines = line_count(new);
                EditHunk {
                    id: Some(format!("hunk-{}", index + 1)),
                    path: change.path.clone(),
                    old_start: 1,
                    new_start: 1,
                    old_lines: old_lines as u32,
                    new_lines: new_lines as u32,
                    diff: diff_preview(old, new, max_diff_lines),
                    reverse_patch: (self.exact && change.reverse_is_representable())
                        .then(|| change.reverse_patch(old_lines)),
                }
            })
            .collect()
    }
}

fn line_count(text: &str) -> usize {
    memchr_iter(b'\n', text.as_bytes()).count()
        + usize::from(!text.is_empty() && !text.ends_with('\n'))
}

fn diff_preview(old: &str, new: &str, limit: usize) -> Vec<HunkDiffLine> {
    if limit == 0 || old == new {
        return Vec::new();
    }
    if old.is_empty() {
        return single_side_preview(new, limit, true);
    }
    if new.is_empty() {
        return single_side_preview(old, limit, false);
    }
    let text_diff = TextDiff::from_lines(old, new);
    text_diff
        .grouped_ops(1)
        .iter()
        .flatten()
        .flat_map(|operation| text_diff.iter_changes(operation))
        .take(limit)
        .map(|line| HunkDiffLine {
            kind: match line.tag() {
                ChangeTag::Equal => HunkDiffLineKind::Context,
                ChangeTag::Delete => HunkDiffLineKind::Removed,
                ChangeTag::Insert => HunkDiffLineKind::Added,
            },
            text: preview_text(line.value()),
            old_line: line.old_index().map(|index| index as u32 + 1),
            new_line: line.new_index().map(|index| index as u32 + 1),
        })
        .collect()
}

fn single_side_preview(mut text: &str, limit: usize, added: bool) -> Vec<HunkDiffLine> {
    let mut diff = Vec::new();
    for index in 0..limit {
        if text.is_empty() {
            break;
        }
        // Match similar's line tokenization, including bare CR and CRLF.
        let bytes = text.as_bytes();
        let end = memchr2(b'\n', b'\r', bytes).map_or(text.len(), |i| {
            i + 1 + usize::from(bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n'))
        });
        let (line, rest) = text.split_at(end);
        text = rest;
        let line_number = index as u32 + 1;
        diff.push(HunkDiffLine {
            kind: if added {
                HunkDiffLineKind::Added
            } else {
                HunkDiffLineKind::Removed
            },
            text: preview_text(line),
            old_line: (!added).then_some(line_number),
            new_line: added.then_some(line_number),
        });
    }
    diff
}

fn preview_text(line: &str) -> String {
    line.trim_end_matches('\n')
        .trim_end_matches('\r')
        .to_string()
}

impl PatchFileChange {
    fn reverse_is_representable(&self) -> bool {
        [&self.old_content, &self.overwritten_move_content]
            .into_iter()
            .flatten()
            .all(|text| !text.contains('\r') && (text.is_empty() || text.ends_with('\n')))
    }

    fn reverse_patch(&self, old_lines: usize) -> String {
        fn restore(patch: &mut String, path: &str, content: Option<&str>) {
            if let Some(content) = content {
                patch.push_str("*** Add File: ");
                patch.push_str(path);
                patch.push('\n');
                // Only exact, LF-terminated preimages reach this function.
                for line in content.split_inclusive('\n') {
                    patch.push('+');
                    patch.push_str(line);
                }
            } else {
                patch.push_str("*** Delete File: ");
                patch.push_str(path);
                patch.push('\n');
            }
        }
        let old_size = self.old_content.as_ref().map_or(0, String::len) + old_lines;
        let overwritten_size = self
            .overwritten_move_content
            .as_ref()
            .map_or(0, |content| content.len() + line_count(content));
        let mut patch = String::with_capacity(
            64 + self.path.len()
                + self.move_from.as_ref().map_or(0, String::len)
                + old_size
                + overwritten_size,
        );
        patch.push_str("*** Begin Patch\n");
        if let Some(source) = &self.move_from {
            restore(&mut patch, source, self.old_content.as_deref());
            restore(
                &mut patch,
                &self.path,
                self.overwritten_move_content.as_deref(),
            );
        } else {
            restore(&mut patch, &self.path, self.old_content.as_deref());
        }
        patch.push_str("*** End Patch\n");
        patch
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct PatchFailure {
    pub message: String,
    pub partial: PatchOutcome,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn previous_preview(old: &str, new: &str) -> Vec<HunkDiffLine> {
        let diff = TextDiff::from_lines(old, new);
        diff.grouped_ops(1)
            .iter()
            .flatten()
            .flat_map(|op| diff.iter_changes(op))
            .map(|line| HunkDiffLine {
                kind: match line.tag() {
                    ChangeTag::Equal => HunkDiffLineKind::Context,
                    ChangeTag::Delete => HunkDiffLineKind::Removed,
                    ChangeTag::Insert => HunkDiffLineKind::Added,
                },
                text: line
                    .value()
                    .trim_end_matches('\n')
                    .trim_end_matches('\r')
                    .to_owned(),
                old_line: line.old_index().map(|index| index as u32 + 1),
                new_line: line.new_index().map(|index| index as u32 + 1),
            })
            .collect()
    }

    #[test]
    fn limited_diff_is_the_same_prefix_as_the_full_preview() {
        let texts = [
            "",
            "\n",
            "a\r\n\r\nb",
            "\rabc\n\r\r",
            "café\rmañana\n",
            "b\na\n",
        ];
        let long = "first\r\nsecond\nthird\rlast\n".repeat(200);
        for old in texts.into_iter().chain([long.as_str()]) {
            for new in texts.into_iter().chain([long.as_str()]) {
                assert_eq!(line_count(old), old.lines().count());
                let expected = previous_preview(old, new);
                for limit in [0, 1, 4, 400, usize::MAX] {
                    assert_eq!(
                        diff_preview(old, new, limit),
                        expected[..expected.len().min(limit)],
                    );
                }
            }
        }
    }

    #[test]
    fn preview_limit_keeps_full_move_rollback() {
        let change = PatchFileChange {
            path: "dst".into(),
            kind: 'M',
            old_content: Some("source\n\n".into()),
            new_content: Some("edited\n".into()),
            move_from: Some("src".into()),
            overwritten_move_content: Some("target\n\n".into()),
        };
        let outcome = PatchOutcome {
            changes: vec![change],
            ..PatchOutcome::default()
        };
        let preview = &outcome.hunks_with_max_diff_lines(0)[0];
        assert!(preview.diff.is_empty());
        assert_eq!(
            preview.reverse_patch.as_deref(),
            Some(
                "*** Begin Patch\n*** Add File: src\n+source\n+\n*** Add File: dst\n+target\n+\n*** End Patch\n"
            )
        );
    }
}
