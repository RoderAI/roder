use super::{Context, Page, PathBuf, Switcher, Target, Window, Workspace};
use anyhow::{Context as _, Result, ensure};
use std::{sync::Arc, time::Duration};
use tokio::time::timeout;

impl Workspace {
    pub(super) fn local_checkout(&self) -> Option<PathBuf> {
        self.projects
            .iter()
            .find(|p| p.id == self.active_project_id())
            .and_then(|p| match &p.target {
                Target::Local(dir) => Some(dir.clone()),
                _ => None,
            })
    }

    pub(super) fn setup_ssh(
        &mut self,
        mut picker: Switcher,
        host: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let project = self.local_checkout();
        let request = Arc::new(());
        picker.open(Page::SshProgress(
            request.clone(),
            format!("Preparing project on {host}…"),
        ));
        self.switcher = Some(picker);
        cx.notify();
        let task = self
            .runtime
            .spawn(async move { setup(&host, &origin(project).await?).await });
        cx.spawn_in(w, async move |this, cx| {
            let result = task
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("SSH setup failed")));
            let _ = this.update_in(cx, |app, w, cx| {
                let Some(Page::SshProgress(current, message)) =
                    app.switcher.as_mut().map(|s| &mut s.page)
                else {
                    return;
                };
                if !Arc::ptr_eq(current, &request) {
                    return;
                }
                match result {
                    Ok(dest) => {
                        app.switcher = None;
                        app.open_project(Target::Ssh(dest), w, cx);
                    }
                    Err(error) => *message = error.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
pub(super) async fn origin(project: Option<PathBuf>) -> anyhow::Result<String> {
    let Some(dir) = project else {
        anyhow::bail!("Select a local GitHub project first")
    };
    let mut git = tokio::process::Command::new("git");
    #[cfg(windows)]
    git.creation_flags(0x08000000); // CREATE_NO_WINDOW
    let out = git
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .args(["remote", "get-url", "origin"])
        .output()
        .await?;
    ensure!(
        out.status.success(),
        "Open a GitHub checkout with an origin first"
    );
    repository(&String::from_utf8_lossy(&out.stdout))
        .ok_or_else(|| anyhow::anyhow!("Open a GitHub checkout with an origin first"))
}

// Only a public HTTPS origin goes to the remote. Never forward local Git credentials.
pub(super) fn repository(origin: &str) -> Option<String> {
    let repo = [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
    ]
    .iter()
    .find_map(|prefix| origin.trim().strip_prefix(prefix))?
    .trim_end_matches('/')
    .trim_end_matches(".git");
    let (owner, name) = repo.split_once('/')?;
    [owner, name]
        .iter()
        .all(|part| {
            !part.is_empty()
                && !part.starts_with(['.', '-'])
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
        .then(|| repo.to_owned())
}

pub(super) async fn setup(destination: &str, repo: &str) -> Result<String> {
    let (shell, path) = roder::remote_shell(destination)?;
    ensure!(path.is_none(), "Choose a machine without a folder path");
    let url = format!("https://github.com/{repo}.git");
    ensure!(
        repository(&url).as_deref() == Some(repo),
        "Invalid GitHub repository"
    );
    let (_, name) = repo.split_once('/').unwrap();
    let canonical = repo.to_ascii_lowercase();
    let script = format!(
        r#"set -eu
cd "$HOME"
if [ ! -e '{name}' ]; then
    GIT_TERMINAL_PROMPT=0 git clone -- '{url}' '{name}'
fi
cd '{name}'
[ "$(git rev-parse --show-toplevel)" = "$(pwd -P)" ] || exit 1
origin=$(git remote get-url origin | LC_ALL=C tr '[:upper:]' '[:lower:]')
case "${{origin%.git}}" in
    'https://github.com/{canonical}'|'git@github.com:{canonical}'|'ssh://git@github.com/{canonical}') ;;
    *) exit 1 ;;
esac
printf '\nFLASH_DIR %s\n' "$(pwd -P)""#
    );
    let stdout = timeout(Duration::from_secs(300), shell.run(&script))
        .await?
        .with_context(|| format!("Check Git access and the existing ~/{name} folder"))?;
    let dir = stdout
        .lines()
        .last()
        .and_then(|l| l.strip_prefix("FLASH_DIR /"))
        .context("Missing remote project path")?;
    Ok(format!("{destination}/{dir}"))
}

#[cfg(test)]
mod tests {
    use super::repository;
    #[test]
    fn validates_repository_before_building_remote_script() {
        for origin in [
            "ssh://git@github.com/org/demo.git",
            "git@github.com:org/demo",
            "https://github.com/org/demo.git",
        ] {
            assert_eq!(repository(origin).as_deref(), Some("org/demo"));
        }
        for origin in [
            "https://user@github.com/org/name",
            "https://github.com/org/..",
            "git@github.com:x/--help",
            "https://github.com/org/name;echo",
            "https://github.com/org/name/extra",
        ] {
            assert!(repository(origin).is_none());
        }
    }
}
