use std::collections::BTreeSet;
use std::path::PathBuf;

use roder_protocol::WorkspaceRoot;

use super::index::{IndexedFile, RootIndex, direct_empty_dirs, enumerate_walk_files};
use super::path_utils::{normalize_relative_path, rank_path};
use super::preview::{TextWindow, decode_text_window};

#[test]
fn root_index_synthesizes_directories_from_files() {
    let index = RootIndex::new(vec![
        IndexedFile {
            path: "roadmap/status.md".to_string(),
            name: "status.md".to_string(),
            size: 1,
            modified_ms: None,
        },
        IndexedFile {
            path: "src/main.rs".to_string(),
            name: "main.rs".to_string(),
            size: 1,
            modified_ms: None,
        },
    ]);
    assert!(index.directories.contains("roadmap"));
    assert!(index.directories.contains("src"));
    assert_eq!(
        index.child_dirs[""].iter().cloned().collect::<Vec<_>>(),
        vec!["roadmap".to_string(), "src".to_string()]
    );
}

#[test]
fn normalize_relative_path_rejects_escape_paths() {
    assert!(normalize_relative_path("roadmap/status.md", false).is_ok());
    assert!(normalize_relative_path("/tmp/status.md", false).is_err());
    assert!(normalize_relative_path("../status.md", false).is_err());
    assert!(normalize_relative_path("", false).is_err());
    assert_eq!(normalize_relative_path("", true).unwrap(), "");
}

#[test]
fn ranked_query_prefers_exact_basename() {
    let exact = IndexedFile {
        path: "docs/status.md".to_string(),
        name: "status.md".to_string(),
        size: 1,
        modified_ms: None,
    };
    let weak = IndexedFile {
        path: "docs/state-updates.md".to_string(),
        name: "state-updates.md".to_string(),
        size: 1,
        modified_ms: None,
    };
    let exact_score = rank_path("status.md", &exact.path, &exact.name).unwrap().0;
    let weak_score = rank_path("status.md", &weak.path, &weak.name)
        .map(|rank| rank.0)
        .unwrap_or(i64::MIN);
    assert!(exact_score > weak_score);
}

#[test]
fn decode_text_window_handles_boundaries_and_binary() {
    // A clean window decodes whole.
    let TextWindow::Text { skipped, text } = decode_text_window("αβγ".as_bytes()) else {
        panic!("expected text");
    };
    assert_eq!(skipped, 0);
    assert_eq!(text, "αβγ");

    // "αβ" is four bytes (α = 0..2, β = 2..4); a window that starts inside α
    // skips the dangling continuation byte and resumes at β.
    let bytes = "αβ".as_bytes();
    let TextWindow::Text { skipped, text } = decode_text_window(&bytes[1..]) else {
        panic!("expected text");
    };
    assert_eq!(skipped, 1);
    assert_eq!(text, "β");

    // A window that ends mid-character drops the incomplete trailing char.
    let TextWindow::Text { skipped, text } = decode_text_window(&bytes[..3]) else {
        panic!("expected text");
    };
    assert_eq!(skipped, 0);
    assert_eq!(text, "α");

    assert!(matches!(
        decode_text_window(&[b'a', 0, b'b']),
        TextWindow::Binary
    ));
    assert!(matches!(
        decode_text_window(&[0xFF, 0xFE, b'a']),
        TextWindow::Unsupported
    ));
}

#[test]
fn fallback_walk_indexes_non_git_files() {
    let root = temp_root("fallback-walk");
    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::write(root.join("docs/readme.md"), "hello").unwrap();
    std::fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
    std::fs::write(root.join("node_modules/pkg/index.js"), "ignored").unwrap();
    // Roots are canonicalized before enumeration (build_root_index does this);
    // do the same here so symlinked temp dirs (e.g. macOS /var -> /private/var)
    // do not get filtered out by the in-root path check.
    let root = root.canonicalize().unwrap();

    let files = enumerate_walk_files(&root).unwrap();
    let paths = files.into_iter().map(|file| file.path).collect::<Vec<_>>();
    assert_eq!(paths, ["docs/readme.md"]);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn direct_empty_dirs_hides_ignored_directories() {
    let root_dir = temp_root("empty-dirs");
    std::fs::create_dir_all(root_dir.join("visible-dir")).unwrap();
    std::fs::create_dir_all(root_dir.join("ignored-dir")).unwrap();
    std::fs::write(root_dir.join(".gitignore"), "ignored-dir/\n").unwrap();
    let canonical = root_dir.canonicalize().unwrap();
    let root = WorkspaceRoot {
        id: "root-1".to_string(),
        path: canonical.to_string_lossy().to_string(),
        name: "repo".to_string(),
    };

    let names = direct_empty_dirs(&root, "", BTreeSet::new())
        .into_iter()
        .map(|entry| entry.name)
        .collect::<BTreeSet<_>>();

    assert!(names.contains("visible-dir"));
    assert!(!names.contains("ignored-dir"));
    let _ = std::fs::remove_dir_all(root_dir);
}

fn temp_root(prefix: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "roder-workspace-files-{prefix}-{}",
        uuid::Uuid::new_v4()
    ))
}
