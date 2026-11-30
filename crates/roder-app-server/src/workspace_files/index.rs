use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use ignore::WalkBuilder;
use roder_api::version_control::{
    RegistryVcsProviderResolver, VcsListFilesRequest, VcsProviderResolution, VcsProviderResolver,
    VcsResolveRequest,
};
use roder_protocol::{
    JsonRpcError, Workspace, WorkspaceFileEntry, WorkspaceFileKind, WorkspaceFilesIndexState,
    WorkspaceFilesRootStatus, WorkspaceFilesStatus, WorkspaceRoot,
};

use super::path_utils::{
    ancestor_dirs, basename, ignored_path, ignored_relative_path, join_relative, modified_ms,
    parent_path, path_to_slash, rank_path, scoped_existing_dir,
};
use super::{RootCache, invalid_params};

#[derive(Debug, Clone)]
pub(super) struct RootIndex {
    pub(super) files: Vec<IndexedFile>,
    pub(super) directories: BTreeSet<String>,
    pub(super) child_dirs: BTreeMap<String, BTreeSet<String>>,
    child_files: BTreeMap<String, Vec<usize>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct IndexedFile {
    pub(super) path: String,
    pub(super) name: String,
    pub(super) size: u64,
    pub(super) modified_ms: Option<u64>,
}

#[derive(Debug)]
pub(super) struct QueryCandidate {
    pub(super) entry: WorkspaceFileEntry,
    pub(super) score: i64,
    pub(super) match_positions: Vec<usize>,
}

impl RootIndex {
    pub(super) fn new(mut files: Vec<IndexedFile>) -> Self {
        files.sort_by(|left, right| left.path.cmp(&right.path));
        files.dedup_by(|left, right| left.path == right.path);
        let mut directories = BTreeSet::new();
        let mut child_dirs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut child_files: BTreeMap<String, Vec<usize>> = BTreeMap::new();

        for (index, file) in files.iter().enumerate() {
            let parent = parent_path(&file.path);
            child_files.entry(parent.clone()).or_default().push(index);
            for dir in ancestor_dirs(&file.path) {
                let parent = parent_path(&dir);
                directories.insert(dir.clone());
                child_dirs.entry(parent).or_default().insert(dir);
            }
        }

        Self {
            files,
            directories,
            child_dirs,
            child_files,
        }
    }

    pub(super) fn children(&self, root: &WorkspaceRoot, path: &str) -> Vec<WorkspaceFileEntry> {
        let mut entries = Vec::new();
        if let Some(dirs) = self.child_dirs.get(path) {
            entries.extend(dirs.iter().map(|dir| WorkspaceFileEntry {
                root_id: root.id.clone(),
                root_name: root.name.clone(),
                path: dir.clone(),
                name: basename(dir).to_string(),
                kind: WorkspaceFileKind::Directory,
                has_children: self.has_children(dir),
                size: None,
                modified_ms: None,
            }));
        }
        if let Some(files) = self.child_files.get(path) {
            entries.extend(
                files
                    .iter()
                    .map(|file_index| self.files[*file_index].entry(root)),
            );
        }
        entries
    }

    pub(super) fn query(&self, root: &WorkspaceRoot, query: &str) -> Vec<QueryCandidate> {
        let mut candidates = self
            .directories
            .iter()
            .filter_map(|directory| {
                let name = basename(directory);
                let (score, match_positions) = rank_path(query, directory, name)?;
                Some(QueryCandidate {
                    entry: self.directory_entry(root, directory),
                    score,
                    match_positions,
                })
            })
            .collect::<Vec<_>>();
        candidates.extend(self.files.iter().filter_map(|file| {
            let (score, match_positions) = rank_path(query, &file.path, &file.name)?;
            Some(QueryCandidate {
                entry: file.entry(root),
                score,
                match_positions,
            })
        }));
        candidates
    }

    fn directory_entry(&self, root: &WorkspaceRoot, path: &str) -> WorkspaceFileEntry {
        WorkspaceFileEntry {
            root_id: root.id.clone(),
            root_name: root.name.clone(),
            path: path.to_string(),
            name: basename(path).to_string(),
            kind: WorkspaceFileKind::Directory,
            has_children: self.has_children(path),
            size: None,
            modified_ms: None,
        }
    }

    pub(super) fn file(&self, path: &str) -> Option<&IndexedFile> {
        self.files
            .binary_search_by(|file| file.path.as_str().cmp(path))
            .ok()
            .map(|index| &self.files[index])
    }

    fn has_children(&self, dir: &str) -> bool {
        self.child_dirs
            .get(dir)
            .is_some_and(|dirs| !dirs.is_empty())
            || self
                .child_files
                .get(dir)
                .is_some_and(|files| !files.is_empty())
    }
}

impl IndexedFile {
    pub(super) fn entry(&self, root: &WorkspaceRoot) -> WorkspaceFileEntry {
        WorkspaceFileEntry {
            root_id: root.id.clone(),
            root_name: root.name.clone(),
            path: self.path.clone(),
            name: self.name.clone(),
            kind: WorkspaceFileKind::File,
            has_children: false,
            size: Some(self.size),
            modified_ms: self.modified_ms,
        }
    }
}

pub(super) struct BuiltRootIndex {
    pub(super) index: RootIndex,
    pub(super) build_time_ms: u64,
}

pub(super) async fn build_root_index(
    resolver: &RegistryVcsProviderResolver,
    root: PathBuf,
) -> anyhow::Result<BuiltRootIndex> {
    let start = Instant::now();
    let canonical = {
        let root = root.clone();
        tokio::task::spawn_blocking(move || root.canonicalize()).await??
    };
    // Prefer the workspace's resolved VCS provider so enumeration honors that
    // VCS's own tracking and ignore rules. Providers that cannot enumerate
    // (or workspaces with no provider) fall back to an ignore-aware walk.
    let provider_files = enumerate_via_provider(resolver, &canonical).await;
    let files = {
        let canonical = canonical.clone();
        tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<IndexedFile>> {
            match provider_files {
                Some(absolute_paths) => {
                    let mut files = Vec::new();
                    for absolute in absolute_paths {
                        if let Some(file) = indexed_file(&canonical, &absolute)? {
                            files.push(file);
                        }
                    }
                    Ok(files)
                }
                None => enumerate_walk_files(&canonical),
            }
        })
        .await??
    };
    Ok(BuiltRootIndex {
        index: RootIndex::new(files),
        build_time_ms: start.elapsed().as_millis() as u64,
    })
}

/// Ask the workspace's resolved VCS provider to enumerate its files. Returns
/// `None` when there is no available provider or the provider does not support
/// file listing, signalling the caller to fall back to a filesystem walk.
async fn enumerate_via_provider(
    resolver: &RegistryVcsProviderResolver,
    root: &Path,
) -> Option<Vec<PathBuf>> {
    let resolution = resolver
        .resolve_provider(VcsResolveRequest {
            workspace_root: root.to_path_buf(),
            preferred_provider_id: None,
        })
        .await
        .ok()?;
    let VcsProviderResolution::Available { provider, .. } = resolution else {
        return None;
    };
    match provider
        .list_files(VcsListFilesRequest {
            workspace_root: root.to_path_buf(),
        })
        .await
    {
        Ok(listing) => Some(listing.files),
        Err(_) => None,
    }
}

pub(super) fn enumerate_walk_files(root: &Path) -> anyhow::Result<Vec<IndexedFile>> {
    let mut files = Vec::new();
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
        let entry = entry.map_err(std::io::Error::other)?;
        if let Some(file) = indexed_file(root, entry.path())? {
            files.push(file);
        }
    }
    Ok(files)
}

fn indexed_file(root: &Path, path: &Path) -> anyhow::Result<Option<IndexedFile>> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Ok(None);
    }
    let Some(relative_path) = relative_path(root, path)? else {
        return Ok(None);
    };
    if relative_path.is_empty() || ignored_relative_path(&relative_path) {
        return Ok(None);
    }
    Ok(Some(IndexedFile {
        name: basename(&relative_path).to_string(),
        path: relative_path,
        size: metadata.len(),
        modified_ms: modified_ms(&metadata),
    }))
}

fn relative_path(root: &Path, path: &Path) -> anyhow::Result<Option<String>> {
    let absolute = match path.canonicalize() {
        Ok(path) => path,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    if !absolute.starts_with(root) {
        return Ok(None);
    }
    Ok(Some(path_to_slash(
        absolute
            .strip_prefix(root)?
            .components()
            .collect::<PathBuf>(),
    )))
}

pub(super) fn selected_root(
    workspace: &Workspace,
    root_id: Option<&str>,
) -> Result<WorkspaceRoot, JsonRpcError> {
    let selected = root_id.unwrap_or(&workspace.default_root_id);
    workspace
        .roots
        .iter()
        .find(|root| root.id == selected)
        .cloned()
        .ok_or_else(|| invalid_params("unknown rootId"))
}

pub(super) fn selected_roots(
    workspace: &Workspace,
    root_id: Option<&str>,
) -> Result<Vec<WorkspaceRoot>, JsonRpcError> {
    match root_id {
        Some(root_id) => Ok(vec![selected_root(workspace, Some(root_id))?]),
        None => Ok(workspace.roots.clone()),
    }
}

pub(super) fn root_status(
    root: &WorkspaceRoot,
    cache: Option<&RootCache>,
) -> WorkspaceFilesRootStatus {
    let (state, stale, file_count, directory_count, build_time_ms, indexed_at_ms, message) =
        match cache {
            Some(cache) => (
                cache.state,
                matches!(cache.state, WorkspaceFilesIndexState::Stale),
                cache.index.as_ref().map(|index| index.files.len() as u64),
                cache
                    .index
                    .as_ref()
                    .map(|index| index.directories.len() as u64),
                cache.build_time_ms,
                cache.indexed_at_ms,
                cache.message.clone(),
            ),
            None => (
                WorkspaceFilesIndexState::Missing,
                false,
                None,
                None,
                None,
                None,
                Some("workspace file index has not been built".to_string()),
            ),
        };
    WorkspaceFilesRootStatus {
        root_id: root.id.clone(),
        root_name: root.name.clone(),
        state,
        stale,
        file_count,
        directory_count,
        build_time_ms,
        indexed_at_ms,
        message,
    }
}

pub(super) fn aggregate_status(
    workspace: &Workspace,
    roots: Vec<WorkspaceFilesRootStatus>,
) -> WorkspaceFilesStatus {
    let state = if roots
        .iter()
        .any(|root| root.state == WorkspaceFilesIndexState::Building)
    {
        WorkspaceFilesIndexState::Building
    } else if roots
        .iter()
        .any(|root| root.state == WorkspaceFilesIndexState::Failed)
    {
        WorkspaceFilesIndexState::Failed
    } else if roots
        .iter()
        .any(|root| root.state == WorkspaceFilesIndexState::Missing)
    {
        WorkspaceFilesIndexState::Missing
    } else if roots
        .iter()
        .any(|root| root.state == WorkspaceFilesIndexState::Stale)
    {
        WorkspaceFilesIndexState::Stale
    } else {
        WorkspaceFilesIndexState::Ready
    };
    let file_count = roots.iter().filter_map(|root| root.file_count).sum();
    let directory_count = roots.iter().filter_map(|root| root.directory_count).sum();
    let stale = roots.iter().any(|root| root.stale);
    let message = if state == WorkspaceFilesIndexState::Ready {
        None
    } else {
        roots.iter().find_map(|root| root.message.clone())
    };
    WorkspaceFilesStatus {
        workspace_id: workspace.id.clone(),
        state,
        stale,
        roots,
        file_count,
        directory_count,
        message,
    }
}

/// Surface directories that have no indexed files beneath them (empty or
/// ignored-only) so the tree can still show empty folders. Uses the same
/// ignore-aware walk as enumeration so a directory the VCS ignores is not
/// revealed here even though it was correctly excluded from the file index.
pub(super) fn direct_empty_dirs(
    root: &WorkspaceRoot,
    relative_path: &str,
    existing_dirs: BTreeSet<String>,
) -> Vec<WorkspaceFileEntry> {
    let Ok(path) = scoped_existing_dir(root, relative_path) else {
        return Vec::new();
    };
    let mut walk = WalkBuilder::new(&path);
    walk.standard_filters(true)
        .hidden(false)
        .require_git(false)
        .max_depth(Some(1));
    let mut entries = Vec::new();
    for entry in walk.build().flatten() {
        // Depth 0 is the directory being listed; we only want its children.
        if entry.depth() == 0 {
            continue;
        }
        if !entry
            .file_type()
            .is_some_and(|file_type| file_type.is_dir())
        {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let child_path = join_relative(relative_path, &name);
        if existing_dirs.contains(&child_path) || ignored_relative_path(&child_path) {
            continue;
        }
        entries.push(WorkspaceFileEntry {
            root_id: root.id.clone(),
            root_name: root.name.clone(),
            path: child_path,
            name,
            kind: WorkspaceFileKind::Directory,
            has_children: true,
            size: None,
            modified_ms: entry.metadata().ok().and_then(|m| modified_ms(&m)),
        });
    }
    entries
}
