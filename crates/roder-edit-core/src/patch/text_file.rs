// Derived from OpenAI Codex apply-patch at 8b78f4796605bda8e31329537f5fef036e405e66.
// Copyright 2025 OpenAI. Licensed under Apache-2.0; see third-party/codex.
// Adapted for Roder: filesystem-independent parsing and matching.

use memchr::memchr2_iter;

pub(super) type Replacement<'a> = (usize, usize, &'a [String]);

#[derive(Clone, Copy)]
enum LineEnding {
    Lf,
    CrLf,
    Cr,
}

impl LineEnding {
    fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
            Self::Cr => "\r",
        }
    }
}

struct SourceLine<'a> {
    start: usize,
    text: &'a str,
}

impl AsRef<str> for SourceLine<'_> {
    fn as_ref(&self) -> &str {
        self.text
    }
}

pub(super) struct SourceFile<'a> {
    contents: &'a str,
    lines: Vec<SourceLine<'a>>,
    preferred_ending: LineEnding,
}

impl<'a> SourceFile<'a> {
    /// Splits contents into logical lines while retaining each line ending.
    ///
    /// The first existing ending becomes the preferred style for inserted
    /// lines; files without an ending default to LF.
    pub(super) fn parse(contents: &'a str) -> Self {
        let mut lines = Vec::new();
        let mut preferred_ending = None;
        let mut line_start = 0;
        let bytes = contents.as_bytes();

        for cursor in memchr2_iter(b'\r', b'\n', bytes) {
            if cursor < line_start {
                continue; // LF already consumed as part of CRLF.
            }
            let (ending, ending_len) = match bytes[cursor] {
                b'\r' if bytes.get(cursor + 1) == Some(&b'\n') => (LineEnding::CrLf, 2),
                b'\r' => (LineEnding::Cr, 1),
                _ => (LineEnding::Lf, 1),
            };
            preferred_ending.get_or_insert(ending);
            lines.push(SourceLine {
                start: line_start,
                text: &contents[line_start..cursor],
            });
            line_start = cursor + ending_len;
        }

        if line_start < contents.len() {
            lines.push(SourceLine {
                start: line_start,
                text: &contents[line_start..],
            });
        }

        Self {
            contents,
            lines,
            preferred_ending: preferred_ending.unwrap_or(LineEnding::Lf),
        }
    }

    pub(super) fn lines(&self) -> &[impl AsRef<str>] {
        &self.lines
    }

    /// Rebuilds the file from source-ordered, non-overlapping replacements.
    pub(super) fn apply_replacements(&self, replacements: &[Replacement<'_>]) -> String {
        let ending = self.preferred_ending.as_str();
        let mut output = String::with_capacity(self.contents.len());
        let mut source_index = 0;

        for &(start_idx, old_len, new_segment) in replacements {
            debug_assert!(start_idx >= source_index);
            self.append_original(&mut output, source_index, start_idx);
            for line in new_segment {
                output.push_str(line);
                output.push_str(ending);
            }
            source_index = start_idx + old_len;
        }
        self.append_original(&mut output, source_index, self.lines.len());
        output
    }

    fn append_original(&self, output: &mut String, start: usize, end: usize) {
        if start == end {
            return;
        }
        let byte_start = self.lines[start].start;
        let byte_end = self
            .lines
            .get(end)
            .map_or(self.contents.len(), |line| line.start);
        output.push_str(&self.contents[byte_start..byte_end]);
        // An unterminated last source line gets an ending whether or not
        // new lines are appended after it.
        if end == self.lines.len() && !self.contents.ends_with(['\r', '\n']) {
            output.push_str(self.preferred_ending.as_str());
        }
    }
}
