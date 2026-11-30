mod changes;
mod operations;

use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use roder_api::version_control::{
    VcsBase, VcsCapabilities, VcsCapabilityState, VcsChangedFile, VcsError, VcsLineKind,
    VcsLineOfWork, VcsOperation, VcsOperationCapability, VcsProviderId, VcsProviderIdentity,
    VcsSelectionGranularity, VcsStatus, VcsStatusWithChanges, VcsWorkspace,
};

#[derive(Clone)]
pub(crate) struct GitRepo {
    root: PathBuf,
    provider_id: VcsProviderId,
}

struct GitBase {
    name: String,
    merge_base: String,
}

const GIT_COMMAND_TIMEOUT: Duration = Duration::from_secs(30);

// reason: VcsError is roder-api's serde wire error type required by the VcsProvider trait; boxing it would change the shared API.
#[allow(clippy::result_large_err)]
impl GitRepo {
    pub(crate) fn open(workspace: &Path, provider_id: VcsProviderId) -> Result<Self, VcsError> {
        let root = git_at(
            workspace,
            &["rev-parse", "--show-toplevel"],
            &provider_id,
            VcsOperation::Status,
        )?;
        Ok(Self {
            root: PathBuf::from(root.trim()),
            provider_id,
        })
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn status(&self) -> Result<VcsStatus, VcsError> {
        let base = self.base()?;
        let files = self.changed_files(&base.merge_base)?;
        self.status_from_base_and_files(base, &files)
    }

    pub(crate) fn status_with_changes(&self) -> Result<VcsStatusWithChanges, VcsError> {
        let base = self.base()?;
        let files = self.changed_files(&base.merge_base)?;
        let status = self.status_from_base_and_files(base, &files)?;
        Ok(VcsStatusWithChanges { status, files })
    }

    fn status_from_base_and_files(
        &self,
        base: GitBase,
        files: &[VcsChangedFile],
    ) -> Result<VcsStatus, VcsError> {
        Ok(VcsStatus {
            provider: VcsProviderIdentity {
                id: self.provider_id.clone(),
                display_name: "Git".to_string(),
            },
            workspace: VcsWorkspace {
                root: self.root.clone(),
                id: self.rev_parse("HEAD").ok(),
            },
            active_line: self.branch()?.map(|branch| VcsLineOfWork {
                id: branch.clone(),
                name: branch,
                kind: VcsLineKind::Branch,
            }),
            base: Some(VcsBase {
                ref_name: Some(base.name),
                sha: Some(base.merge_base),
            }),
            capabilities: self.capabilities(),
            changed_file_count: files.len() as u32,
        })
    }

    fn capabilities(&self) -> VcsCapabilities {
        git_capabilities(self.has_remote())
    }

    fn base(&self) -> Result<GitBase, VcsError> {
        for candidate in self.base_candidates() {
            if self.rev_parse(&candidate).is_err() {
                continue;
            }
            if let Ok(merge_base) =
                self.git(&["merge-base", "HEAD", &candidate], VcsOperation::Status)
            {
                return Ok(GitBase {
                    name: candidate,
                    merge_base: merge_base.trim().to_string(),
                });
            }
        }
        let head = self.rev_parse("HEAD")?;
        Ok(GitBase {
            name: "HEAD".to_string(),
            merge_base: head,
        })
    }

    fn base_candidates(&self) -> Vec<String> {
        let mut candidates = Vec::new();
        if let Ok(upstream) = self.git(
            &[
                "rev-parse",
                "--abbrev-ref",
                "--symbolic-full-name",
                "@{upstream}",
            ],
            VcsOperation::Status,
        ) {
            let upstream = upstream.trim();
            if !upstream.is_empty() {
                candidates.push(upstream.to_string());
            }
        }
        if let Ok(default_remote) = self.git(
            &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
            VcsOperation::Status,
        ) {
            let default_remote = default_remote.trim();
            if !default_remote.is_empty() {
                candidates.push(default_remote.to_string());
            }
        }
        candidates.extend(["origin/master", "origin/main", "master", "main"].map(str::to_string));
        candidates.dedup();
        candidates
    }

    fn branch(&self) -> Result<Option<String>, VcsError> {
        let branch = self.git(&["rev-parse", "--abbrev-ref", "HEAD"], VcsOperation::Status)?;
        let branch = branch.trim();
        Ok((!branch.is_empty() && branch != "HEAD").then(|| branch.to_string()))
    }

    fn rev_parse(&self, rev: &str) -> Result<String, VcsError> {
        Ok(self
            .git(&["rev-parse", rev], VcsOperation::Status)?
            .trim()
            .to_string())
    }

    fn git(&self, args: &[&str], operation: VcsOperation) -> Result<String, VcsError> {
        git_at(&self.root, args, &self.provider_id, operation)
    }

    fn git_with_paths(
        &self,
        base_args: &[&str],
        paths: &[String],
        operation: VcsOperation,
    ) -> Result<String, VcsError> {
        let mut args = vec!["--literal-pathspecs"];
        args.extend_from_slice(base_args);
        args.extend(paths.iter().map(String::as_str));
        self.git(&args, operation)
    }

    fn validate_paths(&self, paths: &[PathBuf]) -> Result<Vec<String>, VcsError> {
        paths
            .iter()
            .map(|path| normalized_relative_path(&self.provider_id, path))
            .collect()
    }

    fn has_remote(&self) -> bool {
        self.git(&["remote"], VcsOperation::Status)
            .map(|output| output.lines().any(|line| !line.trim().is_empty()))
            .unwrap_or(false)
    }
}

fn git_capabilities(has_remote: bool) -> VcsCapabilities {
    let sync_state = if has_remote {
        VcsCapabilityState::Supported
    } else {
        VcsCapabilityState::Unsupported
    };
    let sync_reason = (!has_remote).then(|| "git repository has no remotes configured".to_string());
    VcsCapabilities {
        operations: vec![
            VcsOperationCapability::new(VcsOperation::Status, VcsCapabilityState::Supported),
            VcsOperationCapability::new(VcsOperation::ChangesList, VcsCapabilityState::Supported),
            VcsOperationCapability::new(VcsOperation::ChangesRead, VcsCapabilityState::Supported),
            VcsOperationCapability::new(VcsOperation::Selection, VcsCapabilityState::Partial)
                .with_granularities(vec![VcsSelectionGranularity::Path]),
            VcsOperationCapability::new(
                VcsOperation::SnapshotCreate,
                VcsCapabilityState::Supported,
            )
            .with_granularities(vec![VcsSelectionGranularity::Path]),
            VcsOperationCapability::new(VcsOperation::Restore, VcsCapabilityState::Supported)
                .with_granularities(vec![VcsSelectionGranularity::Path]),
            VcsOperationCapability::new(VcsOperation::LineList, VcsCapabilityState::Supported),
            VcsOperationCapability::new(VcsOperation::LineSwitch, VcsCapabilityState::Supported),
            sync_capability(VcsOperation::SyncFetch, sync_state, sync_reason.clone()),
            sync_capability(VcsOperation::SyncPull, sync_state, sync_reason.clone()),
            sync_capability(VcsOperation::SyncPush, sync_state, sync_reason),
        ],
    }
}

fn sync_capability(
    operation: VcsOperation,
    state: VcsCapabilityState,
    reason: Option<String>,
) -> VcsOperationCapability {
    let mut capability = VcsOperationCapability::new(operation, state);
    capability.reason = reason;
    capability
}

// reason: VcsError is roder-api's serde wire error type required by the VcsProvider trait; boxing it would change the shared API.
#[allow(clippy::result_large_err)]
fn normalized_relative_path(provider_id: &str, path: &Path) -> Result<String, VcsError> {
    if path.as_os_str().is_empty() || path.is_absolute() {
        return Err(VcsError::PathInvalid {
            provider_id: provider_id.to_string(),
            path: path.to_path_buf(),
            message: "path must be a relative repository path".to_string(),
        });
    }
    let normalized = path.to_string_lossy().replace('\\', "/");
    if normalized.starts_with(':') {
        return Err(VcsError::PathInvalid {
            provider_id: provider_id.to_string(),
            path: path.to_path_buf(),
            message: "git pathspec magic is not allowed".to_string(),
        });
    }
    if normalized
        .split('/')
        .any(|component| component.is_empty() || component == "." || component == "..")
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(VcsError::PathInvalid {
            provider_id: provider_id.to_string(),
            path: path.to_path_buf(),
            message: "path must stay inside the repository".to_string(),
        });
    }
    Ok(normalized)
}

// reason: VcsError is roder-api's serde wire error type required by the VcsProvider trait; boxing it would change the shared API.
#[allow(clippy::result_large_err)]
fn git_at(
    cwd: &Path,
    args: &[&str],
    provider_id: &str,
    operation: VcsOperation,
) -> Result<String, VcsError> {
    let command = format!("git {}", args.join(" "));
    let mut child = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|err| VcsError::CommandFailed {
            provider_id: provider_id.to_string(),
            operation,
            command: command.clone(),
            exit_code: None,
            stderr: err.to_string(),
        })?;
    let stdout = child.stdout.take().ok_or_else(|| VcsError::CommandFailed {
        provider_id: provider_id.to_string(),
        operation,
        command: command.clone(),
        exit_code: None,
        stderr: "failed to capture git stdout".to_string(),
    })?;
    let stderr = child.stderr.take().ok_or_else(|| VcsError::CommandFailed {
        provider_id: provider_id.to_string(),
        operation,
        command: command.clone(),
        exit_code: None,
        stderr: "failed to capture git stderr".to_string(),
    })?;
    let stdout_reader = read_pipe(stdout);
    let stderr_reader = read_pipe(stderr);
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < GIT_COMMAND_TIMEOUT => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = join_pipe(stdout_reader);
                let _ = join_pipe(stderr_reader);
                return Err(VcsError::CommandFailed {
                    provider_id: provider_id.to_string(),
                    operation,
                    command: command.clone(),
                    exit_code: None,
                    stderr: format!("timed out after {}s", GIT_COMMAND_TIMEOUT.as_secs()),
                });
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = join_pipe(stdout_reader);
                let _ = join_pipe(stderr_reader);
                return Err(VcsError::CommandFailed {
                    provider_id: provider_id.to_string(),
                    operation,
                    command: command.clone(),
                    exit_code: None,
                    stderr: err.to_string(),
                });
            }
        }
    };
    let stdout = join_pipe(stdout_reader).map_err(|err| VcsError::CommandFailed {
        provider_id: provider_id.to_string(),
        operation,
        command: command.clone(),
        exit_code: None,
        stderr: err.to_string(),
    })?;
    let stderr = join_pipe(stderr_reader).map_err(|err| VcsError::CommandFailed {
        provider_id: provider_id.to_string(),
        operation,
        command: command.clone(),
        exit_code: None,
        stderr: err.to_string(),
    })?;
    if status.success() {
        return Ok(String::from_utf8_lossy(&stdout).into_owned());
    }
    Err(VcsError::CommandFailed {
        provider_id: provider_id.to_string(),
        operation,
        command,
        exit_code: status.code(),
        stderr: String::from_utf8_lossy(&stderr).trim().to_string(),
    })
}

fn read_pipe<R>(mut reader: R) -> JoinHandle<std::io::Result<Vec<u8>>>
where
    R: Read + Send + 'static,
{
    thread::spawn(move || {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes)?;
        Ok(bytes)
    })
}

fn join_pipe(handle: JoinHandle<std::io::Result<Vec<u8>>>) -> std::io::Result<Vec<u8>> {
    handle
        .join()
        .unwrap_or_else(|_| Err(std::io::Error::other("failed to join git output reader")))
}
