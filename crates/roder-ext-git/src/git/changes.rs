use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use roder_api::version_control::{
    VcsChangeArea, VcsChangedContentPage, VcsChangedFile, VcsChangedFileStatus, VcsError,
    VcsOperation, VcsReadChangedContentRequest,
};

use super::{GitRepo, normalized_relative_path};

// reason: VcsError is roder-api's serde wire error type required by the VcsProvider trait; boxing it would change the shared API.
#[allow(clippy::result_large_err)]
impl GitRepo {
    pub(super) fn changed_files(&self, merge_base: &str) -> Result<Vec<VcsChangedFile>, VcsError> {
        let mut files = self.tracked_files(merge_base)?;
        for path in self.untracked_files()? {
            files.entry(path.clone()).or_insert_with(|| VcsChangedFile {
                path: PathBuf::from(path),
                old_path: None,
                status: VcsChangedFileStatus::Untracked,
                areas: vec![VcsChangeArea::Untracked],
                additions: 0,
                deletions: 0,
                binary: false,
            });
        }
        self.apply_change_areas(merge_base, &mut files)?;
        self.apply_numstat(merge_base, &mut files)?;
        self.apply_untracked_counts(&mut files);

        let mut files = files.into_values().collect::<Vec<_>>();
        files.sort_by(|left, right| left.path.cmp(&right.path));
        Ok(files)
    }

    pub(crate) fn list_changes(&self) -> Result<Vec<VcsChangedFile>, VcsError> {
        let base = self.base()?;
        self.changed_files(&base.merge_base)
    }

    /// Enumerate tracked and untracked-but-non-ignored files under `scope`,
    /// returning absolute paths. `scope` is used as a git pathspec so a
    /// workspace root that is a subdirectory of the repository only sees its
    /// own files.
    pub(crate) fn list_files(&self, scope: &Path) -> Result<Vec<PathBuf>, VcsError> {
        let scope_arg = scope.to_string_lossy().to_string();
        let output = self.git(
            &[
                "-c",
                "core.quotePath=false",
                "--literal-pathspecs",
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "--",
                &scope_arg,
            ],
            VcsOperation::FileList,
        )?;
        Ok(output
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|relative| self.root.join(relative))
            .collect())
    }

    pub(crate) fn list_changes_against_base(
        &self,
        base_sha: &str,
    ) -> Result<Vec<VcsChangedFile>, VcsError> {
        self.changed_files(base_sha)
    }

    pub(crate) fn read_changed_content(
        &self,
        request: VcsReadChangedContentRequest,
    ) -> Result<VcsChangedContentPage, VcsError> {
        let path = normalized_relative_path(&self.provider_id, &request.path)?;
        let base = self.base()?;
        let untracked = self.untracked_files()?.contains(&path);
        let (content, binary) = match request.area {
            Some(VcsChangeArea::Untracked) => {
                if untracked {
                    self.untracked_patch(&path)?
                } else {
                    (String::new(), false)
                }
            }
            area => {
                if area.is_none() && untracked {
                    self.untracked_patch(&path)?
                } else {
                    self.tracked_changed_content(
                        &base.merge_base,
                        &path,
                        area,
                        request.ignore_whitespace,
                    )?
                }
            }
        };
        let lines = content.lines().collect::<Vec<_>>();
        let offset = request.offset.min(lines.len() as u32) as usize;
        let limit = request.limit.max(1) as usize;
        let end = offset.saturating_add(limit).min(lines.len());
        let mut page = lines[offset..end].join("\n");
        if !page.is_empty() {
            page.push('\n');
        }

        Ok(VcsChangedContentPage {
            path: request.path,
            content: Some(page),
            offset: offset as u32,
            total_lines: lines.len() as u32,
            next_offset: (end < lines.len()).then_some(end as u32),
            binary,
        })
    }

    fn tracked_files(
        &self,
        merge_base: &str,
    ) -> Result<BTreeMap<String, VcsChangedFile>, VcsError> {
        let output = self.git(
            &["diff", "--name-status", merge_base, "--"],
            VcsOperation::ChangesList,
        )?;
        let mut files = BTreeMap::new();
        for line in output.lines().filter(|line| !line.trim().is_empty()) {
            let columns = line.split('\t').collect::<Vec<_>>();
            let status_text = columns.first().copied().unwrap_or_default();
            let status = match status_text.chars().next().unwrap_or('M') {
                'A' => VcsChangedFileStatus::Added,
                'D' => VcsChangedFileStatus::Deleted,
                'R' => VcsChangedFileStatus::Renamed,
                _ => VcsChangedFileStatus::Modified,
            };
            let (old_path, path) =
                if matches!(status, VcsChangedFileStatus::Renamed) && columns.len() >= 3 {
                    (Some(PathBuf::from(columns[1])), columns[2].to_string())
                } else {
                    (
                        None,
                        columns.get(1).copied().unwrap_or_default().to_string(),
                    )
                };
            if path.is_empty() {
                continue;
            }
            files.insert(
                path.clone(),
                VcsChangedFile {
                    path: PathBuf::from(path),
                    old_path,
                    status,
                    areas: Vec::new(),
                    additions: 0,
                    deletions: 0,
                    binary: false,
                },
            );
        }
        Ok(files)
    }

    fn apply_change_areas(
        &self,
        merge_base: &str,
        files: &mut BTreeMap<String, VcsChangedFile>,
    ) -> Result<(), VcsError> {
        for path in self.changed_paths(&["diff", "--name-only", merge_base, "HEAD", "--"])? {
            add_change_area(files, &path, VcsChangeArea::Committed);
        }
        for path in self.changed_paths(&["diff", "--cached", "--name-only", "HEAD", "--"])? {
            add_change_area(files, &path, VcsChangeArea::Staged);
        }
        for path in self.changed_paths(&["diff", "--name-only", "--"])? {
            add_change_area(files, &path, VcsChangeArea::Unstaged);
        }
        for file in files.values_mut() {
            file.areas.sort();
            file.areas.dedup();
        }
        Ok(())
    }

    fn changed_paths(&self, args: &[&str]) -> Result<Vec<String>, VcsError> {
        let output = self.git(args, VcsOperation::ChangesList)?;
        Ok(output
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(ToOwned::to_owned)
            .collect())
    }

    fn apply_numstat(
        &self,
        merge_base: &str,
        files: &mut BTreeMap<String, VcsChangedFile>,
    ) -> Result<(), VcsError> {
        let output = self.git(
            &["diff", "--numstat", merge_base, "--"],
            VcsOperation::ChangesList,
        )?;
        for line in output.lines().filter(|line| !line.trim().is_empty()) {
            let columns = line.split('\t').collect::<Vec<_>>();
            if columns.len() < 3 {
                continue;
            }
            let Some(file) = files.get_mut(columns[2]) else {
                continue;
            };
            file.binary = columns[0] == "-" || columns[1] == "-";
            file.additions = columns[0].parse().unwrap_or(0);
            file.deletions = columns[1].parse().unwrap_or(0);
        }
        Ok(())
    }

    pub(super) fn untracked_files(&self) -> Result<BTreeSet<String>, VcsError> {
        let output = self.git(
            &["ls-files", "--others", "--exclude-standard"],
            VcsOperation::ChangesList,
        )?;
        Ok(output
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(ToOwned::to_owned)
            .collect())
    }

    fn apply_untracked_counts(&self, files: &mut BTreeMap<String, VcsChangedFile>) {
        for file in files
            .values_mut()
            .filter(|file| matches!(file.status, VcsChangedFileStatus::Untracked))
        {
            match untracked_file_text(&self.root.join(&file.path)) {
                Ok(Some(text)) => {
                    file.binary = false;
                    file.additions = text.lines().count() as u32;
                }
                Ok(None) => {
                    file.binary = true;
                    file.additions = 0;
                }
                Err(_) => file.additions = 0,
            }
        }
    }

    fn untracked_patch(&self, path: &str) -> Result<(String, bool), VcsError> {
        let full_path = self.root.join(path);
        let Some(text) =
            untracked_file_text(&full_path).map_err(|err| VcsError::CommandFailed {
                provider_id: self.provider_id.clone(),
                operation: VcsOperation::ChangesRead,
                command: format!("read {}", full_path.display()),
                exit_code: None,
                stderr: err.to_string(),
            })?
        else {
            return Ok((
                format!(
                    "diff --git a/{path} b/{path}\nnew file mode 100644\nBinary files /dev/null and b/{path} differ\n"
                ),
                true,
            ));
        };
        let mut patch = format!(
            "diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n"
        );
        patch.push_str(&format!("@@ -0,0 +1,{} @@\n", text.lines().count()));
        for line in text.lines() {
            patch.push('+');
            patch.push_str(line);
            patch.push('\n');
        }
        Ok((patch, false))
    }

    fn tracked_changed_content(
        &self,
        merge_base: &str,
        path: &str,
        area: Option<VcsChangeArea>,
        ignore_whitespace: bool,
    ) -> Result<(String, bool), VcsError> {
        let mut args = vec![
            "--literal-pathspecs",
            "diff",
            "--no-ext-diff",
            "--unified=80",
        ];
        if ignore_whitespace {
            args.push("-w");
        }
        append_diff_area_args(&mut args, merge_base, area);
        args.extend(["--", path]);

        Ok((
            self.git(&args, VcsOperation::ChangesRead)?,
            self.tracked_path_is_binary_for_area(merge_base, path, area)?,
        ))
    }

    fn tracked_path_is_binary_for_area(
        &self,
        merge_base: &str,
        path: &str,
        area: Option<VcsChangeArea>,
    ) -> Result<bool, VcsError> {
        let mut args = vec!["--literal-pathspecs", "diff", "--numstat"];
        append_diff_area_args(&mut args, merge_base, area);
        args.extend(["--", path]);
        let output = self.git(&args, VcsOperation::ChangesRead)?;
        Ok(output.lines().any(|line| {
            let columns = line.split('\t').collect::<Vec<_>>();
            columns.len() >= 2 && columns[0] == "-" && columns[1] == "-"
        }))
    }
}

fn append_diff_area_args<'a>(
    args: &mut Vec<&'a str>,
    merge_base: &'a str,
    area: Option<VcsChangeArea>,
) {
    match area {
        Some(VcsChangeArea::Committed) => args.extend([merge_base, "HEAD"]),
        Some(VcsChangeArea::Staged) => args.extend(["--cached", "HEAD"]),
        Some(VcsChangeArea::Unstaged) => {}
        Some(VcsChangeArea::Untracked) => {}
        None => args.push(merge_base),
    }
}

fn add_change_area(files: &mut BTreeMap<String, VcsChangedFile>, path: &str, area: VcsChangeArea) {
    if let Some(file) = files.get_mut(path) {
        file.areas.push(area);
    }
}

fn untracked_file_text(path: &Path) -> std::io::Result<Option<String>> {
    let bytes = std::fs::read(path)?;
    Ok(String::from_utf8(bytes).ok())
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;
    use crate::provider::GIT_VCS_PROVIDER_ID;

    fn unique_temp(prefix: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()))
    }

    fn git(workspace: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args(args)
            .current_dir(workspace)
            .status()
            .unwrap();
        assert!(
            status.success(),
            "git command failed: git {}",
            args.join(" ")
        );
    }

    fn write(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, content).unwrap();
    }

    #[test]
    fn list_files_includes_tracked_and_untracked_but_not_ignored() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let workspace = unique_temp("roder-ext-git-list-files");
        std::fs::create_dir_all(&workspace).unwrap();
        let workspace = std::fs::canonicalize(workspace).unwrap();
        git(&workspace, &["init"]);
        git(&workspace, &["config", "user.email", "test@example.com"]);
        git(&workspace, &["config", "user.name", "Test User"]);
        write(&workspace.join(".gitignore"), "ignored.log\n");
        write(&workspace.join("tracked.txt"), "tracked\n");
        git(&workspace, &["add", ".gitignore", "tracked.txt"]);
        git(&workspace, &["commit", "-m", "initial"]);
        write(&workspace.join("untracked.txt"), "untracked\n");
        write(&workspace.join("ignored.log"), "ignored\n");
        write(&workspace.join("nested/scoped.txt"), "scoped\n");

        let repo = GitRepo::open(&workspace, GIT_VCS_PROVIDER_ID.to_string()).unwrap();
        let mut files = repo
            .list_files(&workspace.join("nested"))
            .unwrap()
            .into_iter()
            .map(|path| path.strip_prefix(&workspace).unwrap().to_path_buf())
            .collect::<Vec<_>>();
        files.sort();

        assert_eq!(files, vec![PathBuf::from("nested/scoped.txt")]);

        let mut all_files = repo
            .list_files(&workspace)
            .unwrap()
            .into_iter()
            .map(|path| path.strip_prefix(&workspace).unwrap().to_path_buf())
            .collect::<Vec<_>>();
        all_files.sort();
        assert_eq!(
            all_files,
            vec![
                PathBuf::from(".gitignore"),
                PathBuf::from("nested/scoped.txt"),
                PathBuf::from("tracked.txt"),
                PathBuf::from("untracked.txt"),
            ]
        );

        std::fs::remove_dir_all(workspace).unwrap();
    }
}
