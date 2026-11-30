use super::seek_sequence::seek_sequence;
use super::{ApplyPatchFileUpdateMode, Hunk, UpdateFileChunk, derive_new_contents, parse_patch};

/// Deterministic SplitMix64 PRNG so randomized property tests are 100%
/// reproducible without external crate dependencies.
#[derive(Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn usize(&mut self, bound: usize) -> usize {
        if bound == 0 {
            return 0;
        }
        (self.next_u64() as usize) % bound
    }

    fn bool(&mut self) -> bool {
        (self.next_u64() & 1) == 1
    }

    fn choose<'a, T>(&mut self, slice: &'a [T]) -> &'a T {
        &slice[self.usize(slice.len())]
    }
}

const UTF8_ATOMS: &[&str] = &[
    "alpha",
    "beta",
    "gamma",
    "fn main()",
    "let x = 42;",
    "café",
    "naïve",
    "日本語テスト",
    "привет мир",
    "🦀🚀✨",
    "a\u{0301}b", // combining acute accent
    "dash\u{2014}em",
    "dash\u{2013}en",
    "minus\u{2212}sign",
    "\u{2018}single\u{2019}",
    "\u{201C}double\u{201D}",
    "nbsp\u{00A0}space",
    "wide\u{3000}space",
    "   ",
    "\t\t",
    "",
];

fn random_line(rng: &mut Rng) -> String {
    let parts = rng.usize(4);
    let mut line = String::new();
    if rng.bool() {
        line.push_str(rng.choose(&["", "  ", "    ", "\t"]));
    }
    for i in 0..parts {
        if i > 0 {
            line.push_str(rng.choose(&[" ", "\t", "\u{00A0}", "-", ":", "/"]));
        }
        line.push_str(rng.choose(UTF8_ATOMS));
    }
    if rng.bool() {
        line.push_str(rng.choose(&["", " ", "  ", "\t"]));
    }
    line
}

fn tagged_line(rng: &mut Rng, tag: usize) -> String {
    let indent = rng.choose(&["", "  ", "    ", "\t"]);
    let atom = rng.choose(UTF8_ATOMS);
    let trail = rng.choose(&["", " ", "  ", "\t"]);
    format!("{indent}L{tag:04}::{atom}{trail}")
}

fn ascii_normalize_unicode(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2014}' | '\u{2015}'
            | '\u{2212}' => '-',
            '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' => '\'',
            '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' => '"',
            '\u{00A0}' | '\u{2002}' | '\u{2003}' | '\u{2004}' | '\u{2005}' | '\u{2006}'
            | '\u{2007}' | '\u{2008}' | '\u{2009}' | '\u{200A}' | '\u{202F}' | '\u{205F}'
            | '\u{3000}' => ' ',
            other => other,
        })
        .collect()
}

fn perturb_line(rng: &mut Rng, line: &str) -> String {
    match rng.usize(4) {
        0 => line.to_string(),                                      // exact
        1 => format!("{}   ", line.trim_end()),                     // rstrip difference
        2 => format!("  {}  ", line.trim()),                        // trim difference
        _ => format!(" {} ", ascii_normalize_unicode(line.trim())), // unicode punctuation + trim
    }
}

fn split_with_endings(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            out.push((text[start..i].to_string(), "\r\n".to_string()));
            i += 2;
            start = i;
        } else if bytes[i] == b'\r' {
            out.push((text[start..i].to_string(), "\r".to_string()));
            i += 1;
            start = i;
        } else if bytes[i] == b'\n' {
            out.push((text[start..i].to_string(), "\n".to_string()));
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < text.len() {
        out.push((text[start..].to_string(), String::new()));
    }
    out
}

#[test]
fn seek_sequence_never_panics_and_respects_bounds_on_arbitrary_inputs() {
    let mut rng = Rng::new(0x5EED_0001_2026_1129);
    let modes = [
        ApplyPatchFileUpdateMode::NormalizeToLf,
        ApplyPatchFileUpdateMode::PreserveLineEndings,
    ];

    for case in 0..1500 {
        let line_count = rng.usize(16);
        let pattern_len = rng.usize(18);
        let lines: Vec<String> = (0..line_count).map(|_| random_line(&mut rng)).collect();
        let pattern: Vec<String> = (0..pattern_len).map(|_| random_line(&mut rng)).collect();
        let start = match rng.usize(5) {
            0 => 0,
            1 => rng.usize(line_count.saturating_add(4)),
            2 => line_count,
            3 => line_count.saturating_add(10),
            _ => usize::MAX,
        };
        let eof = rng.bool();
        let mode = *rng.choose(&modes);

        let found = seek_sequence(&lines, &pattern, start, eof, mode);
        if pattern.is_empty() {
            assert_eq!(
                found,
                Some(start),
                "case {case}: empty pattern returns start"
            );
        } else if pattern.len() > lines.len() {
            assert_eq!(
                found, None,
                "case {case}: pattern longer than lines must return None"
            );
        } else if let Some(idx) = found {
            assert!(
                idx + pattern.len() <= lines.len(),
                "case {case}: returned match index {idx} out of bounds"
            );
            if !eof || mode == ApplyPatchFileUpdateMode::PreserveLineEndings {
                assert!(
                    idx >= start,
                    "case {case}: match index {idx} < start {start} (eof={eof}, mode={mode:?})"
                );
            }
        }
    }
}

#[test]
fn seek_sequence_locates_exact_whitespace_and_unicode_perturbed_slices() {
    let mut rng = Rng::new(0x5EED_0002_2026_1129);
    let modes = [
        ApplyPatchFileUpdateMode::NormalizeToLf,
        ApplyPatchFileUpdateMode::PreserveLineEndings,
    ];

    for case in 0..400 {
        let line_count = 1 + rng.usize(24);
        let lines: Vec<String> = (0..line_count)
            .map(|idx| tagged_line(&mut rng, idx))
            .collect();
        let start_pos = rng.usize(line_count);
        let max_len = (line_count - start_pos).min(6);
        let slice_len = 1 + rng.usize(max_len);
        let pattern: Vec<String> = lines[start_pos..start_pos + slice_len]
            .iter()
            .map(|line| perturb_line(&mut rng, line))
            .collect();
        let search_from = rng.usize(start_pos + 1);
        let eof = start_pos + slice_len == line_count && rng.bool();
        let mode = *rng.choose(&modes);

        let found = seek_sequence(&lines, &pattern, search_from, eof, mode);
        assert_eq!(
            found,
            Some(start_pos),
            "case {case}: failed to locate perturbed pattern at {start_pos} (search_from={search_from}, eof={eof}, mode={mode:?})"
        );
    }
}

#[test]
fn derive_new_contents_preserves_endings_and_surrounding_lines_across_random_hunks() {
    let mut rng = Rng::new(0x5EED_0003_2026_1129);

    for case in 0..350 {
        let line_count = 6 + rng.usize(20);
        let style = rng.usize(4);
        let trailing_newline = rng.bool();
        let mut original_lines = Vec::with_capacity(line_count);
        let mut original_text = String::new();
        let mut first_ending: Option<&str> = None;

        for idx in 0..line_count {
            let text = tagged_line(&mut rng, idx);
            let ending = if idx + 1 == line_count && !trailing_newline {
                ""
            } else {
                let chosen = match style {
                    0 => "\n",
                    1 => "\r\n",
                    2 => "\r",
                    _ => *rng.choose(&["\n", "\r\n", "\r"]),
                };
                first_ending.get_or_insert(chosen);
                chosen
            };
            original_text.push_str(&text);
            original_text.push_str(ending);
            original_lines.push((text, ending.to_string()));
        }
        let preferred_ending = first_ending.unwrap_or("\n");

        // Build 1..=3 non-overlapping ordered chunks with surrounding context.
        let mut chunks = Vec::new();
        let mut expected_preserved: Vec<(String, String)> = Vec::new();
        let mut expected_normalized: Vec<String> = Vec::new();
        let mut cursor = 0usize;
        let max_hunks = 1 + rng.usize(3);

        for hunk_idx in 0..max_hunks {
            let remaining = line_count.saturating_sub(cursor);
            if remaining < 3 {
                break;
            }
            let gap = rng.usize(remaining - 2);
            for item in &original_lines[cursor..cursor + gap] {
                expected_preserved.push(item.clone());
                expected_normalized.push(item.0.clone());
            }
            cursor += gap;

            let mut chunk = UpdateFileChunk::default();
            // Leading context line (fuzzily perturbed in the patch; PreserveLineEndings
            // keeps the original line verbatim, while NormalizeToLf writes the patch line).
            let leading_ctx = perturb_line(&mut rng, &original_lines[cursor].0);
            chunk.push_context_line(leading_ctx.clone());
            expected_preserved.push(original_lines[cursor].clone());
            expected_normalized.push(leading_ctx);
            cursor += 1;

            // Body: delete 0..=2 lines and insert 0..=2 lines (at least one change).
            let max_del = (line_count - cursor).saturating_sub(1).min(2);
            let del_count = rng.usize(max_del + 1);
            let ins_count = if del_count == 0 {
                1 + rng.usize(2)
            } else {
                rng.usize(3)
            };

            for _ in 0..del_count {
                chunk
                    .old_lines
                    .push(perturb_line(&mut rng, &original_lines[cursor].0));
                cursor += 1;
            }
            for ins in 0..ins_count {
                let inserted = format!(
                    "INSERTED_c{case}_h{hunk_idx}_i{ins}_{}",
                    rng.choose(UTF8_ATOMS)
                );
                chunk.new_lines.push(inserted.clone());
                expected_preserved.push((inserted.clone(), preferred_ending.to_string()));
                expected_normalized.push(inserted);
            }

            // Trailing context line.
            if cursor < line_count {
                let trailing_ctx = perturb_line(&mut rng, &original_lines[cursor].0);
                chunk.push_context_line(trailing_ctx.clone());
                expected_preserved.push(original_lines[cursor].clone());
                expected_normalized.push(trailing_ctx);
                cursor += 1;
            }

            chunks.push(chunk);
        }

        for item in &original_lines[cursor..] {
            expected_preserved.push(item.clone());
            expected_normalized.push(item.0.clone());
        }
        // SourceFile normalizes any unterminated line to the preferred ending.
        for (_, ending) in &mut expected_preserved {
            if ending.is_empty() {
                *ending = preferred_ending.to_string();
            }
        }

        let preserved = derive_new_contents(
            &original_text,
            "fuzz.txt",
            &chunks,
            ApplyPatchFileUpdateMode::PreserveLineEndings,
        )
        .unwrap_or_else(|err| panic!("case {case}: preserve-endings patch failed: {err}"));

        let actual_preserved = split_with_endings(&preserved);
        assert_eq!(
            actual_preserved, expected_preserved,
            "case {case}: surrounding lines or line endings corrupted in PreserveLineEndings mode"
        );

        // NormalizeToLf mode must also succeed without panicking on pure LF/UTF-8 inputs
        // and preserve every line outside patched hunks verbatim.
        if style == 0 {
            let normalized = derive_new_contents(
                &original_text,
                "fuzz.txt",
                &chunks,
                ApplyPatchFileUpdateMode::NormalizeToLf,
            )
            .unwrap_or_else(|err| panic!("case {case}: normalize-to-lf patch failed: {err}"));
            let actual_lf: Vec<String> = split_with_endings(&normalized)
                .into_iter()
                .map(|(text, ending)| {
                    assert_eq!(ending, "\n");
                    text
                })
                .collect();
            assert_eq!(
                actual_lf, expected_normalized,
                "case {case}: LF mode lines diverged from expected"
            );
        }
    }
}

#[test]
fn parsed_random_patches_never_panic_during_derive_new_contents() {
    let mut rng = Rng::new(0x5EED_0004_2026_1129);
    let modes = [
        ApplyPatchFileUpdateMode::NormalizeToLf,
        ApplyPatchFileUpdateMode::PreserveLineEndings,
    ];

    for _ in 0..400 {
        let line_count = rng.usize(10);
        let sep = *rng.choose(&["\n", "\r\n", "\r"]);
        let mut original = String::new();
        for i in 0..line_count {
            if i > 0 {
                original.push_str(sep);
            }
            original.push_str(&random_line(&mut rng));
        }
        if rng.bool() {
            original.push_str(sep);
        }

        let mut patch = String::from("*** Begin Patch\n*** Update File: fuzz.rs\n");
        let chunk_count = 1 + rng.usize(3);
        for _ in 0..chunk_count {
            if rng.bool() {
                patch.push_str("@@\n");
            } else {
                patch.push_str(&format!("@@ {}\n", random_line(&mut rng)));
            }
            let body_lines = 1 + rng.usize(5);
            for _ in 0..body_lines {
                let prefix = *rng.choose(&[" ", "+", "-"]);
                patch.push_str(prefix);
                patch.push_str(&random_line(&mut rng));
                patch.push('\n');
            }
            if rng.bool() {
                patch.push_str("*** End of File\n");
            }
        }
        patch.push_str("*** End Patch\n");

        if let Ok(parsed) = parse_patch(&patch) {
            for hunk in parsed.hunks {
                if let Hunk::UpdateFile { chunks, .. } = hunk {
                    let mode = *rng.choose(&modes);
                    let _ = derive_new_contents(&original, "fuzz.rs", &chunks, mode);
                }
            }
        }
    }
}
