//! End-to-end tests for the package fetch/store/settings layer. Everything
//! runs against temp directories and local fixtures: no real npm, no network
//! git. The single live test is `#[ignore]`d behind `RODER_PACKAGES_LIVE=1`.

mod lifecycle_and_views;
mod local_and_git;
mod npm;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use roder_config::packages::{InstalledPackage, PackagePaths};

static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn tempdir(name: &str) -> PathBuf {
    let unique = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "roder-pkg-tests-{name}-{}-{nanos}-{unique}",
        std::process::id()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

pub(crate) fn test_paths(name: &str) -> (PackagePaths, PathBuf) {
    let base = tempdir(name);
    let user_dir = base.join("user-roder");
    let workspace = base.join("workspace");
    fs::create_dir_all(&user_dir).unwrap();
    fs::create_dir_all(&workspace).unwrap();
    (
        PackagePaths {
            user_dir,
            workspace: Some(workspace),
            ephemeral_roots: Vec::new(),
            ephemeral_extensions_approved: false,
        },
        base,
    )
}

pub(crate) fn fixture_root() -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/packages/demo-pkg");
    fs::canonicalize(&path).unwrap()
}

pub(crate) fn write(path: &Path, contents: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

pub(crate) fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let dest = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &dest);
        } else {
            fs::copy(entry.path(), &dest).unwrap();
        }
    }
}

pub(crate) fn git(repo: &Path, args: &[&str]) -> String {
    // Ignore the machine's git config (signing, hooks, default branch) so
    // the fixture repos behave the same everywhere.
    let output = Command::new("git")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Roder Tests")
        .env("GIT_AUTHOR_EMAIL", "tests@roder.invalid")
        .env("GIT_COMMITTER_NAME", "Roder Tests")
        .env("GIT_COMMITTER_EMAIL", "tests@roder.invalid")
        .current_dir(repo)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// Creates a local origin repo seeded with the demo-pkg fixture and returns
/// `(repo path, file:// url)`.
pub(crate) fn init_origin_repo(base: &Path) -> (PathBuf, String) {
    let origin = base.join("origin");
    copy_dir(&fixture_root(), &origin);
    git(&origin, &["init", "--initial-branch=main"]);
    git(&origin, &["config", "user.email", "roder@example.test"]);
    git(&origin, &["config", "user.name", "Roder Test"]);
    git(&origin, &["add", "."]);
    git(&origin, &["commit", "-m", "initial package"]);
    let url = format!("file://{}", origin.display());
    (origin, url)
}

pub(crate) fn resource_ids(installed: &InstalledPackage) -> Vec<String> {
    installed
        .resources
        .iter()
        .map(|resource| resource.id())
        .collect()
}
