use std::path::{Path, PathBuf};

use ignore::WalkBuilder;

use crate::workspace::Workspace;

pub(crate) struct GlobOutcome {
    pub(crate) matches: Vec<String>,
    pub(crate) files_considered: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GlobDisplayMode {
    WorkspaceRelative,
    Absolute,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreparedGlobPattern {
    pub(crate) search_root: PathBuf,
    pub(crate) matcher_pattern: String,
    display_mode: GlobDisplayMode,
}

impl PreparedGlobPattern {
    pub(crate) fn display_path(&self, workspace: &Workspace, path: &Path) -> String {
        match self.display_mode {
            GlobDisplayMode::WorkspaceRelative => workspace.display(path),
            GlobDisplayMode::Absolute => path.to_string_lossy().replace('\\', "/"),
        }
    }
}

pub(crate) fn visit_files(
    root: &Path,
    visitor: &mut dyn FnMut(&Path) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    if root.is_file() {
        return visitor(root);
    }
    let mut walk = WalkBuilder::new(root);
    walk.standard_filters(true)
        .hidden(false)
        .require_git(false)
        .filter_entry({
            let root = root.to_path_buf();
            move |entry| !ignored_path(&root, entry.path())
        })
        .sort_by_file_path(|left, right| left.cmp(right));

    for entry in walk.build() {
        let entry = entry?;
        let path = entry.path();
        if path == root {
            continue;
        }
        if entry
            .file_type()
            .is_some_and(|file_type| file_type.is_file())
        {
            visitor(path)?;
        }
    }
    Ok(())
}

fn ignored_path(root: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return true;
    };
    relative.components().any(|component| {
        let value = component.as_os_str().to_string_lossy();
        matches!(value.as_ref(), ".git" | ".roder" | "target")
    })
}

/// Resolve a glob pattern to the directory that should be walked and the
/// string that should be matched for each file. Relative patterns remain
/// workspace-relative. Absolute patterns inside the workspace keep existing
/// relative output, while absolute patterns outside the workspace are allowed
/// when the workspace path scope allows external reads.
pub(crate) fn prepare_glob_pattern(
    workspace: &Workspace,
    pattern: &str,
) -> anyhow::Result<PreparedGlobPattern> {
    let trimmed = pattern.trim();
    if workspace.is_remote() && crate::workspace::is_home_relative(trimmed) {
        anyhow::bail!(
            "home-relative glob patterns are not supported on a remote runner workspace: {trimmed}"
        );
    }
    let expanded = if crate::workspace::is_home_relative(trimmed) {
        crate::workspace::expand_home(trimmed)?
            .to_string_lossy()
            .into_owned()
    } else if trimmed == "workspace://" || trimmed.starts_with("workspace://") {
        // Reuse workspace path resolution so absolute/`..` tails cannot escape.
        workspace
            .resolve_for_write(trimmed)?
            .to_string_lossy()
            .into_owned()
    } else {
        trimmed.to_string()
    };
    let normalized = expanded.replace('\\', "/");
    if !Path::new(&normalized).is_absolute() {
        return Ok(PreparedGlobPattern {
            search_root: workspace.root().to_path_buf(),
            matcher_pattern: normalize_relative_pattern(&normalized),
            display_mode: GlobDisplayMode::WorkspaceRelative,
        });
    }
    // Split off the literal directory prefix (everything before the first
    // wildcard component) so symlinked spellings of the workspace root, like
    // /var vs /private/var on macOS, still resolve inside the workspace.
    let (literal_prefix, wildcard_parts) = split_glob_literal_prefix(&normalized);
    let prefix_path = Path::new(&literal_prefix);
    let resolved_prefix = if workspace.is_remote() {
        normalize_path(prefix_path)
    } else {
        prefix_path
            .canonicalize()
            .unwrap_or_else(|_| normalize_path(prefix_path))
    };
    workspace.ensure_readable_path(&resolved_prefix)?;
    if let Ok(inside) = resolved_prefix.strip_prefix(workspace.root()) {
        let mut relative = inside.to_string_lossy().replace('\\', "/");
        if !wildcard_parts.is_empty() {
            if !relative.is_empty() {
                relative.push('/');
            }
            relative.push_str(&wildcard_parts.join("/"));
        }
        return Ok(PreparedGlobPattern {
            search_root: workspace.root().to_path_buf(),
            matcher_pattern: normalize_relative_pattern(&relative),
            display_mode: GlobDisplayMode::WorkspaceRelative,
        });
    }

    Ok(PreparedGlobPattern {
        matcher_pattern: resolved_absolute_glob_pattern(&resolved_prefix, &wildcard_parts),
        search_root: resolved_prefix,
        display_mode: GlobDisplayMode::Absolute,
    })
}

fn split_glob_literal_prefix(pattern: &str) -> (String, Vec<&str>) {
    let mut literal_parts = Vec::new();
    let mut wildcard_parts = Vec::new();
    for part in pattern.split('/') {
        if !wildcard_parts.is_empty() || part.chars().any(|ch| matches!(ch, '*' | '?' | '[' | '{'))
        {
            wildcard_parts.push(part);
        } else {
            literal_parts.push(part);
        }
    }
    let mut literal_prefix = literal_parts.join("/");
    if pattern.starts_with('/') && literal_prefix.is_empty() {
        literal_prefix.push('/');
    }
    (literal_prefix, wildcard_parts)
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            std::path::Component::RootDir => normalized.push(component.as_os_str()),
            std::path::Component::CurDir => {}
            std::path::Component::Normal(part) => normalized.push(part),
            std::path::Component::ParentDir => {
                normalized.pop();
            }
        }
    }
    normalized
}

fn normalize_absolute_pattern(pattern: &str) -> String {
    let path = normalize_path(Path::new(pattern));
    path.to_string_lossy().replace('\\', "/")
}

fn resolved_absolute_glob_pattern(resolved_prefix: &Path, wildcard_parts: &[&str]) -> String {
    let mut pattern = resolved_prefix.to_string_lossy().replace('\\', "/");
    if !wildcard_parts.is_empty() {
        if !pattern.ends_with('/') {
            pattern.push('/');
        }
        pattern.push_str(&wildcard_parts.join("/"));
    }
    normalize_absolute_pattern(&pattern)
}

pub(crate) fn compile_glob(pattern: &str) -> anyhow::Result<globset::GlobMatcher> {
    globset::GlobBuilder::new(pattern)
        .build()
        .map(|glob| glob.compile_matcher())
        .map_err(|err| anyhow::anyhow!("invalid glob pattern {pattern:?}: {err}"))
}

pub(crate) fn normalize_relative_pattern(pattern: &str) -> String {
    let mut parts = Vec::new();
    let pattern = pattern.replace('\\', "/");
    for part in pattern.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    if parts.is_empty() {
        "*".to_string()
    } else {
        parts.join("/")
    }
}
