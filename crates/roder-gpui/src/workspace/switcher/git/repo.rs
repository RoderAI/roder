use crate::workspace::git_status::{base_ref, command};
use anyhow::{Context, Result, bail, ensure};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::workspace::switcher) enum Operation {
    Branches,
    Changes,
    Pull,
    Sync,
    Rebase,
}

impl Operation {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Branches => "Switch Branch",
            Self::Changes => "View Branch Changes",
            Self::Pull => "Pull",
            Self::Sync => "Sync",
            Self::Rebase => "Rebase",
        }
    }
}

#[derive(Clone)]
pub(in crate::workspace::switcher) enum Action {
    Inspect(Operation),
    Switch(Arc<Head>, String),
    Confirm(Arc<Plan>),
}

pub(in crate::workspace::switcher) enum Output {
    Branches(Arc<Head>, Vec<String>),
    Preview(Arc<Plan>),
    Diff(String, String),
    Done(String),
}

#[derive(PartialEq)]
pub(in crate::workspace::switcher) struct Head {
    root: PathBuf,
    pub branch: String,
    hash: String,
}

#[derive(PartialEq)]
enum Target {
    Base(String, String),
    Upstream {
        remote: String,
        reference: String,
        fetch_url: String,
        push_url: String,
    },
}

#[derive(PartialEq)]
pub(in crate::workspace::switcher) struct Plan {
    operation: Operation,
    head: Head,
    target: Target,
}

impl Plan {
    pub(super) fn description(&self) -> String {
        let effect = match self.operation {
            Operation::Rebase => "Rewrites local commit history. No push.",
            Operation::Sync => {
                "Fast-forward only. Pushes local commits if ahead. Never force pushes."
            }
            _ => "Fast-forward only. No push.",
        };
        format!("{}\n{effect}", self.head.root.display())
    }
    pub(super) fn title(&self) -> String {
        match &self.target {
            Target::Base(base, _) => format!("Rebase {} onto {base}", self.head.branch),
            Target::Upstream {
                remote, reference, ..
            } => {
                let branch = reference.trim_start_matches("refs/heads/");
                let local = &self.head.branch;
                if self.operation == Operation::Sync {
                    format!(
                        "Pull {remote}/{branch} into {local}, then push {local} to {remote}/{branch}"
                    )
                } else {
                    format!("Pull {remote}/{branch} into {local} (fast-forward only)")
                }
            }
        }
    }

    pub(super) fn button(&self) -> &'static str {
        match self.operation {
            Operation::Sync => "Sync and Push",
            Operation::Rebase => "Rebase",
            _ => "Pull",
        }
    }
}

async fn run(root: &Path, args: &[&str]) -> Result<String> {
    let mut cmd = command(root, args);
    cmd.env("GIT_EDITOR", "false")
        .env("GIT_MERGE_AUTOEDIT", "no");
    let output = tokio::time::timeout(Duration::from_secs(90), cmd.output())
        .await
        .context("Git timed out. Check the checkout before retrying.")??;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        let detail = error
            .lines()
            .filter(|line| !line.contains("://"))
            .take(8)
            .collect::<Vec<_>>()
            .join("\n");
        bail!("Git {} failed ({}). {}", args[0], output.status, detail);
    }
    String::from_utf8(output.stdout).context("Git returned non-UTF-8 text")
}

async fn head(root: &Path) -> Result<Head> {
    let branch = run(root, &["symbolic-ref", "--quiet", "HEAD"])
        .await
        .context("Select a local checkout with a named branch (not detached HEAD).")?;
    Ok(Head {
        root: root.to_owned(),
        branch: branch
            .trim()
            .strip_prefix("refs/heads/")
            .context("Not a local branch")?
            .into(),
        hash: run(root, &["rev-parse", "--verify", "HEAD"])
            .await?
            .trim()
            .into(),
    })
}

async fn clean(root: &Path) -> Result<()> {
    let dir = run(root, &["rev-parse", "--absolute-git-dir"]).await?;
    for state in [
        "MERGE_HEAD",
        "REBASE_HEAD",
        "rebase-merge",
        "rebase-apply",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "sequencer",
        "BISECT_LOG",
        "index.lock",
    ] {
        ensure!(
            !Path::new(dir.trim_end()).join(state).try_exists()?,
            "Another Git operation is in progress ({state}). Finish it first."
        );
    }
    ensure!(
        run(
            root,
            &[
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=normal",
                "--ignore-submodules=none"
            ]
        )
        .await?
        .is_empty(),
        "Commit or stash staged, unstaged and untracked changes first. Flash will not stash or discard your work."
    );
    Ok(())
}

async fn plan(head: Head, operation: Operation) -> Result<Plan> {
    let root = &head.root;
    clean(root).await?;
    let target = if operation == Operation::Rebase {
        let (name, hash) = base_ref(root)
            .await
            .context("No default base branch found")?;
        ensure!(name != head.branch, "Already on the base branch {name}");
        Target::Base(name, hash)
    } else {
        let local = format!("refs/heads/{}", head.branch);
        let info = run(
            root,
            &[
                "for-each-ref",
                "--format=%(upstream:remotename)%00%(upstream:remoteref)",
                &local,
            ],
        )
        .await?;
        let (remote, reference) = info
            .trim_end()
            .split_once('\0')
            .context("Missing upstream")?;
        ensure!(
            !remote.is_empty()
                && remote != "."
                && !remote.starts_with('-')
                && reference.starts_with("refs/heads/"),
            "Configure a remote upstream branch for {} first.",
            head.branch
        );
        let fetch_url = run(root, &["remote", "get-url", remote]).await?;
        let push_url = run(root, &["remote", "get-url", "--push", "--all", remote]).await?;
        if operation == Operation::Sync {
            ensure!(
                push_url == fetch_url && push_url.lines().count() == 1,
                "Sync requires one matching fetch and push destination."
            );
        }
        Target::Upstream {
            remote: remote.into(),
            reference: reference.into(),
            fetch_url,
            push_url,
        }
    };
    Ok(Plan {
        operation,
        head,
        target,
    })
}

pub(super) async fn execute(root: PathBuf, action: Action) -> Result<Output> {
    let current = head(&root).await?;
    match action {
        Action::Inspect(Operation::Branches) => {
            let names = run(
                &root,
                &[
                    "for-each-ref",
                    "--sort=-committerdate",
                    "--format=%(refname:strip=2)",
                    "refs/heads/",
                ],
            )
            .await?;
            Ok(Output::Branches(
                Arc::new(current),
                names.lines().map(str::to_owned).collect(),
            ))
        }
        Action::Inspect(Operation::Changes) => {
            let (base, hash) = base_ref(&root)
                .await
                .context("No default base branch found")?;
            let patch = run(
                &root,
                &[
                    "diff",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--no-color",
                    "--merge-base",
                    &hash,
                    "--",
                ],
            )
            .await?;
            Ok(Output::Diff(
                format!("{} against {base} · tracked changes", current.branch),
                patch,
            ))
        }
        Action::Inspect(op) => Ok(Output::Preview(Arc::new(plan(current, op).await?))),
        Action::Switch(from, name) => {
            ensure!(
                current == *from,
                "Checkout changed. Reopen the branch picker."
            );
            clean(&root).await?;
            run(
                &root,
                &["switch", "--no-guess", "--no-overwrite-ignore", "--", &name],
            )
            .await?;
            Ok(Output::Done(format!("Switched to {name}")))
        }
        Action::Confirm(expected) => {
            let actual = plan(current, expected.operation).await?;
            ensure!(
                actual == *expected,
                "Git target changed. Reopen the action to confirm the new target."
            );
            match &actual.target {
                Target::Base(_, hash) => {
                    run(&root, &["rebase", "--no-autostash", "--no-update-refs", hash]).await
                        .context("Rebase stopped. Check Git status; resolve conflicts or abort the rebase before retrying.")?;
                }
                Target::Upstream {
                    remote, reference, ..
                } => {
                    run(
                        &root,
                        &[
                            "pull",
                            "--no-rebase",
                            "--ff-only",
                            "--no-autostash",
                            "--no-recurse-submodules",
                            "--",
                            remote,
                            reference,
                        ],
                    )
                    .await?;
                    if actual.operation == Operation::Sync {
                        let after = head(&root).await?;
                        if after == actual.head {
                            ensure!(
                                plan(after, Operation::Sync).await? == actual,
                                "Push destination changed. Sync again."
                            );
                            let refspec = format!("{}:{reference}", actual.head.hash);
                            run(
                                &root,
                                &[
                                    "-c",
                                    &format!("remote.{remote}.mirror=false"),
                                    "push",
                                    "--no-force",
                                    "--no-follow-tags",
                                    "--recurse-submodules=no",
                                    "--",
                                    remote,
                                    &refspec,
                                ],
                            )
                            .await?;
                        } else {
                            ensure!(
                                after.branch == actual.head.branch,
                                "Branch changed during pull. No push attempted."
                            );
                            return Ok(Output::Done(format!(
                                "Fast-forwarded {} · no push needed",
                                after.branch
                            )));
                        }
                    }
                }
            }
            Ok(Output::Done(format!("Completed: {}", actual.title())))
        }
    }
}

#[cfg(test)]
mod tests;
