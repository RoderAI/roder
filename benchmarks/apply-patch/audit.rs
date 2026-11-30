mod codex_update;
mod parser;
mod seek_sequence;
mod streaming_parser;
mod text_file;

use roder_edit_core::patch as roder;
use std::collections::BTreeMap;
use std::fs;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug)]
pub struct ApplyPatchArgs {
    pub hunks: Vec<parser::Hunk>,
    pub patch: String,
    pub workdir: Option<String>,
    pub environment_id: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ApplyPatchError {
    #[error("{0}")]
    ComputeReplacements(String),
}

fn compare_parse(patch: &str) {
    let codex =
        parser::parse_patch(patch).map(|p| (format!("{:?}", p.hunks), p.patch, p.environment_id));
    let ours =
        roder::parse_patch(patch).map(|p| (format!("{:?}", p.hunks), p.patch, p.environment_id));
    assert_eq!(
        codex.map_err(|e| e.to_string()),
        ours.map_err(|e| e.to_string()),
        "{patch}"
    );
}

fn compare_update(original: &str, patch: &str) {
    let codex = parser::parse_patch(patch).unwrap();
    let ours = roder::parse_patch(patch).unwrap();
    let parser::Hunk::UpdateFile { chunks: codex, .. } = &codex.hunks[0] else {
        panic!("expected Codex update");
    };
    let roder::Hunk::UpdateFile { chunks: ours, .. } = &ours.hunks[0] else {
        panic!("expected Roder update");
    };
    assert_eq!(
        codex_update::derive(original, "f", codex).map_err(|e| e.to_string()),
        roder::derive_new_contents(original, "f", ours, Default::default())
            .map_err(|e| e.to_string()),
        "{patch}; source: {original:?}",
    );
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    fn visit(root: &Path, dir: &Path, paths: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
        if !dir.exists() {
            return;
        }
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let bytes = path.is_file().then(|| fs::read(&path).unwrap());
            paths.insert(path.strip_prefix(root).unwrap().to_path_buf(), bytes);
            if path.is_dir() {
                visit(root, &path, paths);
            }
        }
    }

    let mut paths = BTreeMap::new();
    visit(root, root, &mut paths);
    paths
}

fn scenarios(fixtures: &Path, scratch: &Path) {
    let mut count = 0;
    let mut policy_differences = 0;
    for entry in fs::read_dir(fixtures).unwrap() {
        let scenario = entry.unwrap().path();
        if !scenario.is_dir() {
            continue;
        }
        let name = scenario.file_name().unwrap().to_str().unwrap();
        let root = scratch.join(name);
        fs::create_dir_all(&root).unwrap();
        let initial = snapshot(&scenario.join("input"));
        for (path, bytes) in &initial {
            let path = root.join(path);
            if let Some(bytes) = bytes {
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, bytes).unwrap();
            } else {
                fs::create_dir_all(path).unwrap();
            }
        }
        let patch = fs::read_to_string(scenario.join("patch.txt")).unwrap();
        compare_parse(&patch);
        let result = roder::apply_codex_patch_to_workspace(&root, &patch);
        let actual = snapshot(&root);
        let expected = snapshot(&scenario.join("expected"));
        if name == "015_failure_after_partial_success_leaves_changes" {
            // The standalone Codex CLI commits earlier hunks; Roder preflights all updates.
            assert!(result.is_err());
            assert_eq!(actual, initial);
            assert_ne!(actual, expected);
            policy_differences += 1;
        } else {
            assert_eq!(actual, expected, "{name}: {result:?}");
            count += 1;
        }
    }
    println!(
        "Codex filesystem fixtures: {count} matched, {policy_differences} expected preflight difference"
    );
}

fn update_patch(body: &str) -> String {
    format!("*** Begin Patch\n*** Update File: f\n{body}\n*** End Patch")
}

fn differential_parse() {
    let patches = [
        "*** Begin Patch\n*** End Patch\n*** End Patch",
        "*** Begin Patch\n*** Environment ID: work\n*** Add File: f\n+\n+yes\n*** End Patch",
        "*** Begin Patch\n*** Environment ID: work\n*** Environment ID: other\n*** End Patch",
        "*** Begin Patch\n*** Update File: f\n@@\n x\r\r\n-𝄞\n+yes\n*** End Patch",
        "*** Begin Patch\n*** Update File: f\n@@\n+yes\n*** End of File\n+no\n*** End Patch",
        "*** Begin Patch\n*** Update File: f\n@@\n*** End Patch",
        "*** Begin Patch\n*** Update File: f\n*** Move to: target\n@@\n x\n*** End Patch",
        "*** Begin Patch\n*** Add File: f\n+with trailing space \n*** End Patch",
    ];
    let mut count = 0;
    for patch in patches {
        for line_ending in ["\n", "\r\n"] {
            let patch = patch.replace('\n', line_ending);
            for heredoc in [None, Some("<<EOF"), Some("<<'EOF'"), Some("<<\"EOF\"")] {
                let patch = match heredoc {
                    Some(marker) => format!("{marker}{line_ending}{patch}{line_ending}EOF"),
                    None => patch.clone(),
                };
                compare_parse(&patch);
                count += 1;
            }
        }
    }
    println!(
        "Additional differential parses: {count} matched (hunks, normalized patch, ID, or errors)"
    );
}

fn differential() {
    let mut count = 0;
    let bodies = [
        "@@\n-old\n+new",
        "@@\n-old\n+one\n@@\n-old\n+two",
        "@@\n-old\n+new\n*** End of File",
        "@@\n-old\n+head\n@@\n-old\n+tail\n*** End of File",
        "@@ header\n-old\n+new",
        "@@\n-old\n+new\n old",
        "@@\n+append\n@@\n-old\n+new\n@@\n+append2",
        "@@\n-old\n-\n+new\n+",
        "@@\n-old",
        "@@\n-smart-dash 'quote'\n+plain",
        "@@\n-keep\n+new",
        "@@\n-old\n+new\n ",
        "@@\n-old\n+first\n@@\n-\n+second\n*** End of File",
    ];
    for first in [
        "old",
        "header",
        " old",
        "old \t",
        "smart\u{2014}dash \u{2019}quote\u{2019}",
        "",
    ] {
        for second in ["old", "old ", "keep", ""] {
            for lhs in ["\n", "\r\n", "\r"] {
                for rhs in ["", "\n", "\r\n", "\r"] {
                    let original = format!("{first}{lhs}{second}{rhs}");
                    for body in bodies {
                        compare_update(&original, &update_patch(body));
                        count += 1;
                    }
                }
            }
        }
    }
    println!("In-memory differential updates: {count} matched (output bytes or errors)");
}

fn sample<T>(iterations: u32, mut f: impl FnMut() -> T) -> f64 {
    let start = Instant::now();
    for _ in 0..iterations {
        black_box(f());
    }
    start.elapsed().as_secs_f64() * 1e6 / f64::from(iterations)
}

fn measure<A, B>(
    name: &str,
    iterations: u32,
    mut codex: impl FnMut() -> A,
    mut ours: impl FnMut() -> B,
) {
    black_box(codex());
    black_box(ours());
    let mut upstream = Vec::new();
    let mut roder = Vec::new();
    // Alternate ordering to reduce warm-cache and CPU-frequency bias.
    for round in 0..7 {
        if round % 2 == 0 {
            upstream.push(sample(iterations, &mut codex));
            roder.push(sample(iterations, &mut ours));
        } else {
            roder.push(sample(iterations, &mut ours));
            upstream.push(sample(iterations, &mut codex));
        }
    }
    upstream.sort_by(f64::total_cmp);
    roder.sort_by(f64::total_cmp);
    println!(
        "{name:28} {:>12.2} {:>12.2} {:>9.2}x",
        upstream[3],
        roder[3],
        upstream[3] / roder[3]
    );
}

fn bench_parse(name: &str, patch: &str, iterations: u32) {
    compare_parse(patch);
    measure(
        name,
        iterations,
        || parser::parse_patch(black_box(patch)),
        || roder::parse_patch(black_box(patch)),
    );
}

fn bench_update(name: &str, original: &str, body: &str, iterations: u32) {
    let patch = update_patch(body);
    compare_update(original, &patch);
    let codex = parser::parse_patch(&patch).unwrap();
    let roder = roder::parse_patch(&patch).unwrap();
    let parser::Hunk::UpdateFile { chunks: codex, .. } = &codex.hunks[0] else {
        unreachable!()
    };
    let roder::Hunk::UpdateFile { chunks: ours, .. } = &roder.hunks[0] else {
        unreachable!()
    };
    measure(
        name,
        iterations,
        || codex_update::derive(black_box(original), "f", black_box(codex)),
        || {
            roder::derive_new_contents(
                black_box(original),
                "f",
                black_box(ours),
                Default::default(),
            )
        },
    );
}

fn benchmarks() {
    println!(
        "{:28} {:>12} {:>12} {:>10}",
        "Workload", "Codex (us)", "Roder (us)", "Speedup"
    );
    bench_parse(
        "parse small update",
        &update_patch("@@\n-old\n+new"),
        30_000,
    );
    let large_add = format!(
        "*** Begin Patch\n*** Add File: f\n{}*** End Patch",
        "+a line in the new file\n".repeat(10_000)
    );
    bench_parse("parse 10k added lines", &large_add, 150);
    bench_update(
        "update 3 lines",
        "header\nold\nkeep\n",
        "@@\n-old\n+new",
        100_000,
    );

    let mut large = "ordinary source line with a payload\n".repeat(100_000);
    large.push_str("old\nsmart\u{2014}dash\n");
    bench_update("update 100k LF lines", &large, "@@\n-old\n+new", 10);
    bench_update(
        "update 100k CRLF lines",
        &large.replace('\n', "\r\n"),
        "@@\n-old\n+new",
        10,
    );
    bench_update(
        "unicode fallback after 100k",
        &large,
        "@@\n-smart-dash\n+new",
        10,
    );
    bench_update("no match after 100k", &large, "@@\n-not here\n+new", 10);

    let mut original = String::new();
    let mut patch = String::new();
    for i in 0..1_000 {
        original.push_str(&format!("item {i}\n{}\n", "keep\n".repeat(8)));
        patch.push_str(&format!("@@\n-item {i}\n+new {i}\n"));
    }
    bench_update(
        "update 1000 ordered chunks",
        &original,
        patch.trim_end(),
        100,
    );
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let fixtures = PathBuf::from(args.next().unwrap());
    let scratch = PathBuf::from(args.next().unwrap());
    scenarios(&fixtures, &scratch);
    differential_parse();
    differential();
    if args.next().is_none() {
        benchmarks();
    }
}
