use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use roder_protocol::{JsonRpcError, WorkspaceFileEntry, WorkspaceFileKind, WorkspaceRoot};

use super::{internal_error, invalid_params};

pub(super) fn scoped_existing_dir(
    root: &WorkspaceRoot,
    relative_path: &str,
) -> Result<PathBuf, JsonRpcError> {
    let root_path = PathBuf::from(&root.path);
    let joined = root_path.join(relative_path);
    let canonical = joined.canonicalize().map_err(internal_error)?;
    if !canonical.starts_with(&root_path) || !canonical.is_dir() {
        return Err(invalid_params("path must be a directory inside root"));
    }
    Ok(canonical)
}

pub(super) fn scoped_existing_file(
    root: &WorkspaceRoot,
    relative_path: &str,
) -> Result<PathBuf, JsonRpcError> {
    let root_path = PathBuf::from(&root.path);
    let joined = root_path.join(relative_path);
    let canonical = joined.canonicalize().map_err(internal_error)?;
    if !canonical.starts_with(&root_path) || !canonical.is_file() {
        return Err(invalid_params("path must be a file inside root"));
    }
    Ok(canonical)
}

pub(super) fn normalize_relative_path(
    path: &str,
    allow_empty: bool,
) -> Result<String, JsonRpcError> {
    if path.trim().is_empty() {
        return if allow_empty {
            Ok(String::new())
        } else {
            Err(invalid_params("path must not be empty"))
        };
    }
    let path = Path::new(path);
    if path.is_absolute() {
        return Err(invalid_params("path must be relative to workspace root"));
    }
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => normalized.push(part),
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(invalid_params("path must stay inside workspace root"));
            }
        }
    }
    let normalized = path_to_slash(normalized);
    if normalized.is_empty() && !allow_empty {
        return Err(invalid_params("path must not be empty"));
    }
    Ok(normalized)
}

pub(super) fn path_to_slash(path: PathBuf) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().to_string()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

pub(super) fn sort_entries(entries: &mut [WorkspaceFileEntry]) {
    entries.sort_by(|left, right| {
        entry_kind_order(left)
            .cmp(&entry_kind_order(right))
            .then_with(|| left.name.cmp(&right.name))
            .then_with(|| left.path.cmp(&right.path))
    });
}

fn entry_kind_order(entry: &WorkspaceFileEntry) -> u8 {
    match entry.kind {
        WorkspaceFileKind::Directory => 0,
        WorkspaceFileKind::File => 1,
    }
}

pub(super) fn parent_path(path: &str) -> String {
    path.rsplit_once('/')
        .map(|(parent, _)| parent.to_string())
        .unwrap_or_default()
}

pub(super) fn ancestor_dirs(path: &str) -> Vec<String> {
    let mut dirs = Vec::new();
    let mut current = String::new();
    let parts = path.split('/').collect::<Vec<_>>();
    for part in parts.iter().take(parts.len().saturating_sub(1)) {
        current = join_relative(&current, part);
        dirs.push(current.clone());
    }
    dirs
}

pub(super) fn join_relative(parent: &str, child: &str) -> String {
    if parent.is_empty() {
        child.to_string()
    } else {
        format!("{parent}/{child}")
    }
}

pub(super) fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub(super) fn rank_path(query: &str, path: &str, name: &str) -> Option<(i64, Vec<usize>)> {
    let query = query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return Some((0, Vec::new()));
    }
    let path = path.to_ascii_lowercase();
    let name = name.to_ascii_lowercase();
    let segments = path.split('/').collect::<Vec<_>>();
    let mut score = 0;
    let mut positions = BTreeSet::new();
    for term in query.split_whitespace() {
        let term_positions = subsequence_positions(&path, term)?;
        positions.extend(term_positions);
        if name == term {
            score += 1000;
        } else if segments.contains(&term) {
            score += 800;
        } else if name.contains(term) {
            score += 650;
        } else if path.contains(term) {
            score += 400;
        } else {
            score += 100;
        }
    }
    if name == query {
        score += 500;
    }
    if path.contains(&query) {
        score += 250;
    }
    score -= (path.len() as i64).min(200);
    Some((score, positions.into_iter().collect()))
}

fn subsequence_positions(haystack: &str, needle: &str) -> Option<Vec<usize>> {
    let mut positions = Vec::new();
    let mut chars = needle.chars();
    let mut current = chars.next()?;
    for (index, candidate) in haystack.char_indices() {
        if candidate == current {
            positions.push(index);
            match chars.next() {
                Some(next) => current = next,
                None => return Some(positions),
            }
        }
    }
    None
}

pub(super) fn ignored_path(root: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return true;
    };
    ignored_relative_path(&path_to_slash(relative.components().collect::<PathBuf>()))
}

pub(super) fn ignored_relative_path(path: &str) -> bool {
    path.split('/').any(|component| {
        matches!(
            component,
            ".cache"
                | ".git"
                | ".gradle"
                | ".next"
                | ".nuxt"
                | ".parcel-cache"
                | ".roder"
                | ".svelte-kit"
                | ".turbo"
                | ".vite"
                | ".yarn"
                | "DerivedData"
                | "Pods"
                | "build"
                | "coverage"
                | "dist"
                | "node_modules"
                | "out"
                | "target"
        )
    })
}

pub(super) fn obvious_binary(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .is_some_and(|extension| {
            matches!(
                extension.as_str(),
                "7z" | "a"
                    | "bin"
                    | "bmp"
                    | "class"
                    | "db"
                    | "dylib"
                    | "exe"
                    | "gif"
                    | "gz"
                    | "ico"
                    | "jar"
                    | "jpeg"
                    | "jpg"
                    | "o"
                    | "pdf"
                    | "png"
                    | "sqlite"
                    | "tar"
                    | "ttf"
                    | "wasm"
                    | "webp"
                    | "woff"
                    | "woff2"
                    | "zip"
            )
        })
}

pub(super) fn modified_ms(metadata: &std::fs::Metadata) -> Option<u64> {
    metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as u64)
}

pub(super) fn now_ms() -> i64 {
    (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64
}
