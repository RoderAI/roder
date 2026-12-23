//! Git state belongs to a checkout, not to the person or thread editing it.
use super::{Target, Workspace, labels::WorkLabel};
use gpui::{Context, Task};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Default)]
pub(super) struct Monitor {
    pub branch: Option<String>,
    project: Option<usize>,
    task: Option<Task<()>>,
    data: HashMap<PathBuf, Status>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Status {
    pub labels: Vec<WorkLabel>,
    pub detail: String,
}

impl Monitor {
    pub fn get(&self, project: usize, path: Option<&Path>) -> Option<&Status> {
        if self.project != Some(project) {
            return None;
        }
        self.data.get(path?)
    }
}

impl Workspace {
    pub(super) fn watch_git(&mut self, project: Option<usize>, cx: &mut Context<Self>) {
        let local = project.and_then(|id| {
            self.projects
                .iter()
                .find(|p| p.id == id && matches!(p.target, Target::Local(_)))
        });
        let id = local.map(|p| p.id);
        if self.git.project == id {
            return;
        }
        self.git = Monitor {
            project: id,
            ..Default::default()
        };
        let Some(project) = local else { return };
        let Target::Local(root) = &project.target else {
            return;
        };
        let root = root.clone();
        let runtime = self.runtime.clone();
        let id = project.id;
        self.git.task = Some(cx.spawn(async move |this, cx| {
            loop {
                let Ok(Some(paths)) = this.read_with(cx, |app, _| {
                    let p = app.projects.iter().find(|p| p.id == id)?;
                    let mut threads = HashMap::new();
                    for thread in p.history.iter() {
                        threads.insert((&thread.backend, &thread.id), thread.checkout.as_ref());
                    }
                    for frame in app
                        .tabs
                        .iter()
                        .filter(|t| t.project_id == id)
                        .filter_map(|t| t.frame.as_ref())
                    {
                        threads.insert((&frame.backend, &frame.thread_id), frame.checkout.as_ref());
                    }
                    Some(threads.into_values().flatten().cloned().collect::<Vec<_>>())
                }) else {
                    break;
                };
                let dir = root.clone();
                let Ok((data, branch)) = runtime
                    .spawn(async move {
                        let branch =
                            git(&dir, &["symbolic-ref", "--quiet", "--short", "HEAD"]).await;
                        (scan(dir, paths).await, branch.map(|s| s.trim().to_owned()))
                    })
                    .await
                else {
                    break;
                };
                if this
                    .update(cx, |app, cx| {
                        if app.git.project == Some(id)
                            && (app.git.data != data || app.git.branch != branch)
                        {
                            app.git.data = data;
                            app.git.branch = branch;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(5)).await;
            }
        }));
    }
}

pub(super) fn command(root: &Path, args: &[&str]) -> tokio::process::Command {
    let mut command = tokio::process::Command::new("git");
    command
        .current_dir(root)
        .kill_on_drop(true)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(std::process::Stdio::null())
        .env("GIT_NO_LAZY_FETCH", "1")
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false"])
        .args(args);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    command
}

async fn git(root: &Path, args: &[&str]) -> Option<String> {
    let mut command = command(root, args);
    let result = tokio::time::timeout(Duration::from_secs(3), command.output())
        .await
        .ok()?
        .ok()?;
    result
        .status
        .success()
        .then(|| String::from_utf8_lossy(&result.stdout).into_owned())
}

async fn scan(root: PathBuf, paths: Vec<PathBuf>) -> HashMap<PathBuf, Status> {
    let mut result = HashMap::new();
    if paths.is_empty() {
        return result;
    }
    let Some(list) = git(&root, &["worktree", "list", "--porcelain", "-z"]).await else {
        return result;
    };
    // Never run Git in an arbitrary path supplied by a saved or remote thread.
    let roots: Vec<_> = list
        .split('\0')
        .filter_map(|field| field.strip_prefix("worktree "))
        .map(PathBuf::from)
        .map(|path| path.canonicalize().unwrap_or(path))
        .collect();
    let mut groups = HashMap::<usize, Vec<PathBuf>>::new();
    for path in paths {
        if let Some((index, _)) = roots
            .iter()
            .enumerate()
            .filter(|(_, checkout)| path.starts_with(checkout))
            .max_by_key(|(_, checkout)| checkout.components().count())
        {
            groups.entry(index).or_default().push(path);
        }
    }
    if groups.is_empty() {
        return result;
    }
    let base = base_ref(&root).await;
    for (index, members) in groups {
        let checkout = &roots[index];
        let Some(status) = git(
            checkout,
            &[
                "status",
                "--porcelain=v1",
                "--branch",
                "-z",
                "--untracked-files=normal",
            ],
        )
        .await
        else {
            continue;
        };
        let mut records = status.split('\0');
        let branch = records
            .next()
            .unwrap_or_default()
            .trim_start_matches("## ")
            .split("...")
            .next()
            .unwrap_or_default();
        let mut labels = Vec::new();
        if index != 0 {
            labels.push(WorkLabel::Worktree);
        }
        let mut detail = format!("Git checkout: {branch} · {}", checkout.display());
        if let Some((name, hash)) = &base
            && branch != name.trim_start_matches("origin/")
            && let Some(count) =
                git(checkout, &["rev-list", "--count", "HEAD", "--not", hash]).await
            && let Ok(ahead) = count.trim().parse::<usize>()
            && ahead > 0
        {
            labels.push(WorkLabel::Unmerged);
            let unit = if ahead == 1 { "commit" } else { "commits" };
            detail.push_str(&format!("\n{ahead} {unit} not in {name}"));
        }
        let dirty = unstaged(records);
        if dirty > 0 {
            labels.push(WorkLabel::Unstaged);
            let unit = if dirty == 1 { "path" } else { "paths" };
            detail.push_str(&format!("\n{dirty} unstaged or untracked {unit}"));
        }
        if members.len() > 1 {
            detail.push_str("\nShared by multiple threads");
        }
        let status = Status { labels, detail };
        for path in members.into_iter().collect::<HashSet<_>>() {
            result.insert(path, status.clone());
        }
    }
    result
}

pub(super) async fn base_ref(root: &Path) -> Option<(String, String)> {
    let base = git(
        root,
        &["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"],
    )
    .await;
    let default = base
        .as_deref()
        .map(str::trim)
        .and_then(|s| s.strip_prefix("refs/remotes/origin/"));
    for name in default.map_or_else(|| vec!["main", "master"], |s| vec![s]) {
        for prefix in ["refs/heads/", "refs/remotes/origin/"] {
            let reference = format!("{prefix}{name}");
            if let Some(hash) = git(root, &["rev-parse", "--verify", &reference]).await {
                let label = if prefix == "refs/heads/" {
                    name.to_owned()
                } else {
                    format!("origin/{name}")
                };
                return Some((label, hash.trim().to_owned()));
            }
        }
    }
    None
}

fn unstaged(mut records: std::str::Split<'_, char>) -> usize {
    let mut count = 0;
    while let Some(record) = records.next() {
        let bytes = record.as_bytes();
        if bytes.len() < 3 {
            continue;
        }
        if bytes[1] != b' ' && bytes[1] != b'!' {
            count += 1;
        }
        if matches!(bytes[0], b'R' | b'C') || matches!(bytes[1], b'R' | b'C') {
            records.next();
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn linked_checkout_tracks_dirty_staged_committed_and_merged_changes() {
        use WorkLabel::*;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap().join("main repo");
        let linked = root.with_file_name("linked tree");
        std::fs::create_dir(&root).unwrap();
        git(&root, &["init", "-b", "main"]).await.unwrap();
        git(&root, &["config", "user.email", "test@example.invalid"])
            .await
            .unwrap();
        git(&root, &["config", "user.name", "Test"]).await.unwrap();
        git(&root, &["config", "commit.gpgSign", "false"])
            .await
            .unwrap();
        git(&root, &["commit", "--allow-empty", "-m", "base"])
            .await
            .unwrap();
        git(
            &root,
            &["worktree", "add", "-b", "topic", linked.to_str().unwrap()],
        )
        .await
        .unwrap();
        let paths = vec![
            root.clone(),
            linked.clone(),
            linked.clone(),
            root.with_file_name("unknown"),
        ];
        std::fs::write(linked.join("file"), "hello").unwrap();
        let data = scan(root.clone(), paths.clone()).await;
        assert_eq!(data.len(), 2);
        assert!(data[&root].labels.is_empty());
        assert_eq!(data[&linked].labels, [Worktree, Unstaged]);
        assert!(data[&linked].detail.contains("Shared"));
        git(&linked, &["add", "file"]).await.unwrap();
        assert_eq!(
            scan(root.clone(), paths.clone()).await[&linked].labels,
            [Worktree]
        );
        git(&linked, &["commit", "-m", "change"]).await.unwrap();
        assert_eq!(
            scan(root.clone(), paths.clone()).await[&linked].labels,
            [Worktree, Unmerged]
        );
        git(&root, &["merge", "--ff-only", "topic"]).await.unwrap();
        assert_eq!(scan(root, paths).await[&linked].labels, [Worktree]);
    }

    #[test]
    fn staged_changes_and_rename_sources_do_not_count_as_unstaged() {
        let rows = "M  staged\0R  new\0 M old\0 M edited\0?? new file\0UU conflict\0";
        assert_eq!(unstaged(rows.split('\0')), 3);
    }
}
