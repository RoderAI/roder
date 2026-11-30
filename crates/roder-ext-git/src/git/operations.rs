use std::collections::BTreeSet;
use std::path::PathBuf;

use roder_api::version_control::{
    VcsCapabilityState, VcsError, VcsLineKind, VcsLineOfWork, VcsOperation, VcsOperationCapability,
    VcsOperationResult, VcsRestoreRequest, VcsSelectionGranularity, VcsSelectionRequest,
    VcsSnapshot, VcsSnapshotCreateRequest, VcsSyncOperation, VcsSyncRequest,
};

use super::GitRepo;

// reason: VcsError is roder-api's serde wire error type required by the VcsProvider trait; boxing it would change the shared API.
#[allow(clippy::result_large_err)]
impl GitRepo {
    pub(crate) fn select(
        &self,
        request: VcsSelectionRequest,
    ) -> Result<VcsOperationResult, VcsError> {
        if !matches!(request.granularity, VcsSelectionGranularity::Path) {
            return Err(VcsError::UnsupportedOperation {
                provider_id: self.provider_id.clone(),
                operation: VcsOperation::Selection,
                capability: Some(
                    VcsOperationCapability::new(
                        VcsOperation::Selection,
                        VcsCapabilityState::Partial,
                    )
                    .with_granularities(vec![VcsSelectionGranularity::Path]),
                ),
                message: "git provider supports path selection, not hunk selection".to_string(),
            });
        }
        let paths = self.validate_paths(&request.paths)?;
        self.git_with_paths(&["add", "--"], &paths, VcsOperation::Selection)?;
        Ok(VcsOperationResult {
            provider_id: self.provider_id.clone(),
            message: Some(format!("selected {} path(s)", request.paths.len())),
        })
    }

    pub(crate) fn create_snapshot(
        &self,
        request: VcsSnapshotCreateRequest,
    ) -> Result<VcsSnapshot, VcsError> {
        if request.message.trim().is_empty() {
            return Err(VcsError::UnsupportedOperation {
                provider_id: self.provider_id.clone(),
                operation: VcsOperation::SnapshotCreate,
                capability: None,
                message: "snapshot message is required".to_string(),
            });
        }
        let paths = self.validate_paths(&request.paths)?;
        if request.paths.is_empty() {
            self.git(&["add", "--all"], VcsOperation::SnapshotCreate)?;
            if !self.has_staged_changes()? {
                return Err(VcsError::UnsupportedOperation {
                    provider_id: self.provider_id.clone(),
                    operation: VcsOperation::SnapshotCreate,
                    capability: None,
                    message: "nothing to snapshot".to_string(),
                });
            }
            self.git(
                &[
                    "-c",
                    "core.hooksPath=/dev/null",
                    "commit",
                    "--no-verify",
                    "-m",
                    request.message.as_str(),
                ],
                VcsOperation::SnapshotCreate,
            )?;
        } else {
            self.git_with_paths(&["add", "--"], &paths, VcsOperation::SnapshotCreate)?;
            let mut args = vec![
                "--literal-pathspecs",
                "-c",
                "core.hooksPath=/dev/null",
                "commit",
                "--no-verify",
                "-m",
                request.message.as_str(),
                "--",
            ];
            args.extend(paths.iter().map(String::as_str));
            self.git(&args, VcsOperation::SnapshotCreate)?;
        }
        let id = self.rev_parse("HEAD")?;
        Ok(VcsSnapshot {
            provider_id: self.provider_id.clone(),
            id,
            label: Some(request.message),
        })
    }

    pub(crate) fn restore(
        &self,
        request: VcsRestoreRequest,
    ) -> Result<VcsOperationResult, VcsError> {
        let paths = self.validate_paths(&request.paths)?;
        if request.paths.is_empty() {
            return Err(VcsError::PathInvalid {
                provider_id: self.provider_id.clone(),
                path: PathBuf::new(),
                message: "at least one restore path is required".to_string(),
            });
        }
        let untracked = self.untracked_files()?;
        let (untracked_paths, tracked_paths): (Vec<_>, Vec<_>) = request
            .paths
            .iter()
            .zip(paths.iter())
            .partition(|(_, path)| is_untracked_path(&untracked, path));
        let untracked_paths = untracked_paths
            .into_iter()
            .map(|(_, path)| path.clone())
            .collect::<Vec<_>>();
        let tracked_paths = tracked_paths
            .into_iter()
            .map(|(_, path)| path.clone())
            .collect::<Vec<_>>();
        if !tracked_paths.is_empty() {
            self.git_with_paths(
                &["restore", "--staged", "--worktree", "--"],
                &tracked_paths,
                VcsOperation::Restore,
            )?;
        }
        if !untracked_paths.is_empty() {
            self.git_with_paths(
                &["clean", "-fd", "--"],
                &untracked_paths,
                VcsOperation::Restore,
            )?;
        }
        Ok(VcsOperationResult {
            provider_id: self.provider_id.clone(),
            message: Some(format!("restored {} path(s)", request.paths.len())),
        })
    }

    pub(crate) fn list_lines(&self) -> Result<Vec<VcsLineOfWork>, VcsError> {
        let output = self.git(
            &["branch", "--format=%(refname:short)"],
            VcsOperation::LineList,
        )?;
        Ok(output
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| VcsLineOfWork {
                id: line.trim().to_string(),
                name: line.trim().to_string(),
                kind: VcsLineKind::Branch,
            })
            .collect())
    }

    pub(crate) fn switch_line(&self, line_id: &str) -> Result<VcsOperationResult, VcsError> {
        if !self
            .git(&["status", "--porcelain"], VcsOperation::LineSwitch)?
            .trim()
            .is_empty()
        {
            return Err(VcsError::DirtyWorkspace {
                provider_id: self.provider_id.clone(),
                operation: VcsOperation::LineSwitch,
                message: "cannot switch git branches with a dirty workspace".to_string(),
            });
        }
        self.git(
            &["-c", "core.hooksPath=/dev/null", "switch", line_id],
            VcsOperation::LineSwitch,
        )?;
        Ok(VcsOperationResult {
            provider_id: self.provider_id.clone(),
            message: Some(format!("switched to {line_id}")),
        })
    }

    pub(crate) fn sync(&self, request: VcsSyncRequest) -> Result<VcsOperationResult, VcsError> {
        let operation = sync_operation(&request.operation);
        if !self.has_remote() {
            return Err(VcsError::UnsupportedOperation {
                provider_id: self.provider_id.clone(),
                operation,
                capability: Some(
                    VcsOperationCapability::new(operation, VcsCapabilityState::Unsupported)
                        .with_reason("git repository has no remotes configured"),
                ),
                message: "git repository has no remotes configured".to_string(),
            });
        }
        let args = match request.operation {
            VcsSyncOperation::Fetch => vec!["fetch"],
            VcsSyncOperation::Pull => vec!["pull", "--ff-only"],
            VcsSyncOperation::Push => vec!["push"],
        };
        self.git(&args, operation)?;
        Ok(VcsOperationResult {
            provider_id: self.provider_id.clone(),
            message: Some("sync completed".to_string()),
        })
    }

    fn has_staged_changes(&self) -> Result<bool, VcsError> {
        let output = self.git(
            &["diff", "--cached", "--quiet", "--"],
            VcsOperation::SnapshotCreate,
        );
        match output {
            Ok(_) => Ok(false),
            Err(VcsError::CommandFailed {
                exit_code: Some(1), ..
            }) => Ok(true),
            Err(error) => Err(error),
        }
    }
}

fn sync_operation(operation: &VcsSyncOperation) -> VcsOperation {
    match operation {
        VcsSyncOperation::Fetch => VcsOperation::SyncFetch,
        VcsSyncOperation::Pull => VcsOperation::SyncPull,
        VcsSyncOperation::Push => VcsOperation::SyncPush,
    }
}

fn is_untracked_path(untracked: &BTreeSet<String>, path: &str) -> bool {
    untracked.contains(path)
        || untracked
            .iter()
            .any(|candidate| candidate.starts_with(&format!("{path}/")))
}
