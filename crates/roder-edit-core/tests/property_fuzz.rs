use roder_edit_core::fuzzy::{
    diagnostic_candidates, normalize_for_match, normalized_unique_match_range,
    strip_line_number_prefixes,
};
use roder_edit_core::patch::{
    ApplyPatchFileUpdateMode, Hunk, StreamingPatchParser, derive_new_contents, parse_patch,
};
use roder_edit_core::{EditMatchMode, EditOptions, TextEdit, apply_edit, apply_multi_edit};

/// Deterministic SplitMix64 PRNG for repeatable property/fuzz testing without
/// adding any Cargo dependencies.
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

const UTF8_FRAGMENTS: &[&str] = &[
    "alpha",
    "Beta_42",
    "return value;",
    "café",
    "résumé",
    "日本語コード",
    "한국어",
    "кириллица",
    "🦀🔥🎉",
    "👩\u{200D}🚀",
    "e\u{0301}",
    "em\u{2014}dash",
    "\u{201C}quoted\u{201D}",
    "nbsp\u{00A0}gap",
    "12: prefixed",
    "99 | piped",
    "",
];

fn random_utf8_text(rng: &mut Rng, max_lines: usize) -> String {
    let lines = rng.usize(max_lines + 1);
    let mut out = String::new();
    for i in 0..lines {
        if i > 0 {
            out.push_str(rng.choose(&["\n", "\r\n", "\r"]));
        }
        let parts = rng.usize(4);
        for p in 0..parts {
            if p > 0 {
                out.push_str(rng.choose(&[" ", "\t", "::", " -> ", "\u{00A0}"]));
            }
            out.push_str(rng.choose(UTF8_FRAGMENTS));
        }
    }
    if rng.bool() {
        out.push_str(rng.choose(&["\n", "\r\n"]));
    }
    out
}

fn flip_ascii_case(input: &str, rng: &mut Rng) -> String {
    input
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphabetic() && rng.bool() {
                if ch.is_ascii_lowercase() {
                    ch.to_ascii_uppercase()
                } else {
                    ch.to_ascii_lowercase()
                }
            } else {
                ch
            }
        })
        .collect()
}

fn random_char_chunks(text: &str, rng: &mut Rng, max_chunk_chars: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut chunks = Vec::new();
    let mut idx = 0;
    while idx < chars.len() {
        if rng.usize(8) == 0 {
            chunks.push(String::new());
        }
        let step = 1 + rng.usize(max_chunk_chars.max(1));
        let end = (idx + step).min(chars.len());
        chunks.push(chars[idx..end].iter().collect());
        idx = end;
    }
    if rng.bool() {
        chunks.push(String::new());
    }
    chunks
}

#[test]
fn fuzzy_apply_edit_and_multi_edit_preserve_surrounding_lines_and_utf8() {
    let mut rng = Rng::new(0xF022_0001_2026_1129);

    for case in 0..350 {
        let line_count = 8 + rng.usize(16);
        let use_crlf = rng.bool();
        let eol = if use_crlf { "\r\n" } else { "\n" };
        let trailing_eol = rng.bool();

        let mut lines = Vec::with_capacity(line_count);
        for idx in 0..line_count {
            let indent = *rng.choose(&["", "  ", "    ", "\t"]);
            let frag = *rng.choose(UTF8_FRAGMENTS);
            let trail = *rng.choose(&["", " ", "  ", "\t"]);
            lines.push(format!("{indent}row_{idx:03}_{frag}_end{trail}"));
        }

        // Choose 1..=3 non-overlapping multi-line ranges to edit.
        let mut spans: Vec<(usize, usize)> = Vec::new();
        let mut cursor = 1usize; // leave line 0 untouched as sentinel prefix
        let edit_count = 1 + rng.usize(3);
        for _ in 0..edit_count {
            let remaining = line_count.saturating_sub(cursor + 1); // keep last line untouched
            if remaining < 2 {
                break;
            }
            let gap = rng.usize(remaining - 1);
            cursor += gap;
            let span_len = 1 + rng.usize((line_count - 1 - cursor).min(3));
            spans.push((cursor, cursor + span_len));
            cursor += span_len + 1; // at least 1 untouched line between edits
        }

        let mut original = lines.join(eol);
        if trailing_eol {
            original.push_str(eol);
        }

        let mut edits = Vec::new();
        let mut expected_lines = Vec::new();
        let mut prev = 0usize;

        for (edit_idx, &(start, end)) in spans.iter().enumerate() {
            expected_lines.extend(lines[prev..start].iter().cloned());

            let target_block = lines[start..end].join("\n");
            let mut fuzzy_old = target_block
                .split('\n')
                .map(|line| {
                    // Guarantee at least one ASCII case perturbation ("row_" -> "ROW_") so
                    // this test always exercises ApplySafe's fuzzy line-wise matcher rather
                    // than accidentally falling into an exact substring match.
                    let cased = flip_ascii_case(line, &mut rng).replacen("row_", "ROW_", 1);
                    format!("{}{}", cased.trim_end(), rng.choose(&["", " ", "   "]))
                })
                .collect::<Vec<_>>()
                .join("\n");

            let add_line_numbers = rng.bool();
            if add_line_numbers {
                fuzzy_old = fuzzy_old
                    .split('\n')
                    .enumerate()
                    .map(|(offset, line)| {
                        let line_no = start + offset + 1;
                        if rng.bool() {
                            format!("{line_no}: {line}")
                        } else {
                            format!("  {line_no} | {line}")
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
            }

            let replacement_line = format!(
                "REPLACED_c{case}_e{edit_idx}_{}",
                rng.choose(UTF8_FRAGMENTS)
            );
            // Preserve the target line ending style in the replacement so CRLF
            // files keep consistent endings around the replaced block.
            let new_string = if use_crlf {
                format!("{replacement_line}\r")
            } else {
                replacement_line.clone()
            };

            edits.push(TextEdit {
                old_string: fuzzy_old,
                new_string,
            });
            expected_lines.push(replacement_line);
            prev = end;
        }
        expected_lines.extend(lines[prev..].iter().cloned());

        let mut expected = expected_lines.join(eol);
        if trailing_eol {
            expected.push_str(eol);
        }

        let (updated, outcome) = apply_multi_edit(
            "src/fuzz.rs",
            &original,
            &edits,
            EditOptions {
                fuzzy: EditMatchMode::ApplySafe,
                strip_line_numbers: true,
                reindent_inserted: false,
            },
        )
        .unwrap_or_else(|err| panic!("case {case}: fuzzy multi_edit failed: {err:?}"));

        assert_eq!(outcome.replacements, edits.len());
        assert_eq!(
            updated, expected,
            "case {case}: surrounding lines or CRLF/LF endings were corrupted"
        );
    }
}

#[test]
fn fuzzy_helpers_and_apply_edit_never_panic_on_arbitrary_utf8_boundaries() {
    let mut rng = Rng::new(0xF022_0002_2026_1129);
    let modes = [
        EditMatchMode::Off,
        EditMatchMode::Diagnose,
        EditMatchMode::ApplySafe,
    ];

    for case in 0..600 {
        let haystack = random_utf8_text(&mut rng, 10);
        let needle = if !haystack.is_empty() && rng.bool() {
            // Slice on random valid UTF-8 char boundaries inside haystack.
            let boundaries: Vec<usize> = haystack
                .char_indices()
                .map(|(i, _)| i)
                .chain(std::iter::once(haystack.len()))
                .collect();
            let a = *rng.choose(&boundaries);
            let b = *rng.choose(&boundaries);
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            let slice = &haystack[lo..hi];
            if rng.bool() {
                flip_ascii_case(slice, &mut rng)
            } else {
                slice.to_string()
            }
        } else {
            random_utf8_text(&mut rng, 4)
        };
        let replacement = random_utf8_text(&mut rng, 4);

        let _ = strip_line_number_prefixes(&needle);
        let _ = normalize_for_match(&haystack);
        let _ = diagnostic_candidates(&haystack, &needle, rng.usize(5));

        if let Some(range) = normalized_unique_match_range(&haystack, &needle) {
            assert!(
                range.start <= range.end && range.end <= haystack.len(),
                "case {case}: match range out of bounds"
            );
            assert!(
                haystack.is_char_boundary(range.start) && haystack.is_char_boundary(range.end),
                "case {case}: match range split multi-byte UTF-8 character"
            );
        }

        let options = EditOptions {
            fuzzy: *rng.choose(&modes),
            strip_line_numbers: rng.bool(),
            reindent_inserted: rng.bool(),
        };
        let _ = apply_edit("fuzz.txt", &haystack, &needle, &replacement, options);
    }
}

fn generate_valid_patch(rng: &mut Rng, case: usize) -> (String, Vec<(String, String)>) {
    let eol = if rng.bool() { "\r\n" } else { "\n" };
    let mut patch = String::new();
    patch.push_str("*** Begin Patch");
    patch.push_str(eol);
    if rng.bool() {
        patch.push_str(&format!("*** Environment ID: env-{case}"));
        patch.push_str(eol);
    }

    let mut original_files = Vec::new();
    let hunk_count = 1 + rng.usize(4);
    for h in 0..hunk_count {
        let path = format!("dir_{}/file_{case}_{h}.txt", rng.usize(3));
        match rng.usize(3) {
            0 => {
                // AddFile
                patch.push_str(&format!("*** Add File: {path}{eol}"));
                let lines = 1 + rng.usize(4);
                for l in 0..lines {
                    let frag = *rng.choose(UTF8_FRAGMENTS);
                    patch.push_str(&format!("+add_{case}_{h}_{l}_{frag}{eol}"));
                }
            }
            1 => {
                // DeleteFile
                patch.push_str(&format!("*** Delete File: {path}{eol}"));
            }
            _ => {
                // UpdateFile with matching original contents so we can also apply it.
                let file_eol = if rng.bool() { "\r\n" } else { "\n" };
                let file_lines: Vec<String> = (0..8)
                    .map(|l| format!("orig_{case}_{h}_L{l}_{}", rng.choose(UTF8_FRAGMENTS)))
                    .collect();
                let original = format!("{}{file_eol}", file_lines.join(file_eol));
                original_files.push((path.clone(), original));

                patch.push_str(&format!("*** Update File: {path}{eol}"));
                if rng.bool() {
                    patch.push_str(&format!("*** Move to: moved_{path}{eol}"));
                }
                // First chunk updates line 2 with surrounding context 1 and 3.
                if rng.bool() {
                    patch.push_str(&format!("@@ {}{eol}", file_lines[0]));
                } else {
                    patch.push_str(&format!("@@{eol}"));
                }
                patch.push_str(&format!(" {}{eol}", file_lines[1]));
                patch.push_str(&format!("-{}{eol}", file_lines[2]));
                patch.push_str(&format!(
                    "+updated_{case}_{h}_{}{eol}",
                    rng.choose(UTF8_FRAGMENTS)
                ));
                patch.push_str(&format!(" {}{eol}", file_lines[3]));

                // Optional second chunk near EOF.
                if rng.bool() {
                    patch.push_str(&format!("@@{eol}"));
                    patch.push_str(&format!(" {}{eol}", file_lines[6]));
                    patch.push_str(&format!("-{}{eol}", file_lines[7]));
                    patch.push_str(&format!(
                        "+eof_updated_{case}_{h}_{}{eol}",
                        rng.choose(UTF8_FRAGMENTS)
                    ));
                    if rng.bool() {
                        patch.push_str(&format!("*** End of File{eol}"));
                    }
                }
            }
        }
    }
    patch.push_str("*** End Patch");
    if rng.bool() {
        patch.push_str(eol);
    }
    (patch, original_files)
}

#[test]
fn streaming_patch_parser_matches_parse_patch_across_arbitrary_chunk_boundaries() {
    let mut rng = Rng::new(0xF022_0003_2026_1129);

    for case in 0..250 {
        let (patch, originals) = generate_valid_patch(&mut rng, case);
        let expected = parse_patch(&patch).unwrap_or_else(|err| {
            panic!("case {case}: generated patch should parse: {err}\n{patch}")
        });

        // Test 1-char streaming AND two randomized chunking regimes.
        for max_chunk_chars in [1usize, 5, 23] {
            let chunks = random_char_chunks(&patch, &mut rng, max_chunk_chars);
            let mut parser = StreamingPatchParser::default();
            for piece in &chunks {
                parser.push_delta(piece).unwrap_or_else(|err| {
                    panic!("case {case} (max={max_chunk_chars}): push_delta failed: {err}")
                });
            }
            let streamed = parser.finish().unwrap_or_else(|err| {
                panic!("case {case} (max={max_chunk_chars}): finish failed: {err}")
            });
            assert_eq!(
                streamed, expected.hunks,
                "case {case} (max={max_chunk_chars}): streamed hunks diverged from parse_patch"
            );
        }

        // Also apply each UpdateFile hunk and verify untouched lines (lines 0, 4, 5) survive verbatim.
        for (path, original) in originals {
            let hunk = expected
                .hunks
                .iter()
                .find(|h| matches!(h, Hunk::UpdateFile { path: src, .. } if src.to_string_lossy() == path))
                .expect("update hunk exists");
            if let Hunk::UpdateFile { chunks, .. } = hunk {
                let updated = derive_new_contents(
                    &original,
                    &path,
                    chunks,
                    ApplyPatchFileUpdateMode::PreserveLineEndings,
                )
                .unwrap_or_else(|err| panic!("case {case}: derive_new_contents failed: {err}"));

                let eol = if original.contains("\r\n") {
                    "\r\n"
                } else {
                    "\n"
                };
                let orig_lines: Vec<&str> = original.split(eol).collect();
                let new_lines: Vec<&str> = updated.split(eol).collect();
                assert_eq!(new_lines[0], orig_lines[0], "case {case}: line 0 corrupted");
                assert_eq!(new_lines[4], orig_lines[4], "case {case}: line 4 corrupted");
                assert_eq!(new_lines[5], orig_lines[5], "case {case}: line 5 corrupted");
            }
        }
    }
}

#[test]
fn streaming_patch_parser_never_panics_on_arbitrary_fuzzed_inputs() {
    let mut rng = Rng::new(0xF022_0004_2026_1129);
    let tokens = [
        "*** Begin Patch",
        "*** End Patch",
        "*** Add File: ",
        "*** Delete File: ",
        "*** Update File: ",
        "*** Move to: ",
        "*** Environment ID: ",
        "*** End of File",
        "@@",
        "@@ ctx ",
        "+",
        "-",
        " ",
        "\n",
        "\r\n",
        "\r",
        "🦀日本語",
        "café—‘quoted’",
        "",
    ];

    for _ in 0..600 {
        let piece_count = rng.usize(30);
        let mut raw = String::new();
        for _ in 0..piece_count {
            raw.push_str(rng.choose(&tokens));
            if rng.bool() {
                raw.push_str(rng.choose(UTF8_FRAGMENTS));
            }
        }

        // Batch parser must never panic.
        let _ = parse_patch(&raw);

        // Streaming parser with arbitrary chunk splits must never panic.
        let max_chunk_chars = 1 + rng.usize(11);
        let chunks = random_char_chunks(&raw, &mut rng, max_chunk_chars);
        let mut parser = StreamingPatchParser::default();
        let mut errored = false;
        for chunk in &chunks {
            if parser.push_delta(chunk).is_err() {
                errored = true;
                break;
            }
        }
        if !errored {
            let _ = parser.finish();
        }
    }
}
