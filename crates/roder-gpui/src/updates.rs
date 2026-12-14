//! The updater belongs to the installed Mac client, never the persistent server.
mod feed;
mod install;
mod progress;
use progress::Progress;
pub(crate) use progress::panel;
use tokio::sync::watch;

use crate::app_menu;
use anyhow::{Context, Result};
use gpui::{App, Global, MenuItem, PromptButton, PromptLevel, actions};
use semver::Version;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::runtime::Handle;

const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const VERSION: &str = env!("CARGO_PKG_VERSION");

actions!(flash, [UpdateFlash, AutomaticUpdates]);

#[derive(Clone)]
struct Installation {
    bundle: PathBuf,
    state: PathBuf,
}

impl Installation {
    fn automatic(&self) -> bool {
        matches!(self.state.join("disabled").try_exists(), Ok(false))
    }

    fn toggle(&self) -> Result<()> {
        fs::create_dir_all(&self.state)?;
        let path = self.state.join("disabled");
        if self.automatic() {
            fs::write(path, b"")?;
        } else {
            fs::remove_file(path)?;
        }
        Ok(())
    }

    fn recently_checked(&self) -> bool {
        self.state
            .join("last-check")
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|elapsed| elapsed < INTERVAL)
    }

    async fn check(self, manual: bool, progress: watch::Sender<Progress>) -> Result<Status> {
        fs::create_dir_all(&self.state)?;
        // Each project has its own process. Serialize downloads, and use the
        // installed version so other open windows can offer a restart too.
        let lock = fs::File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.state.join("update.lock"))?;
        if let Err(err) = lock.try_lock() {
            return match err {
                fs::TryLockError::WouldBlock => Ok(Status::Busy),
                fs::TryLockError::Error(err) => Err(err.into()),
            };
        }
        let running = Version::parse(VERSION)?;
        let installed = install::version(&self.bundle)?;
        if installed > running {
            install::verify(&self.bundle, &installed)?;
            return Ok(Status::Ready(installed));
        }
        if !manual && (!self.automatic() || self.recently_checked()) {
            return Ok(Status::Skipped);
        }
        let dir = tempfile::tempdir()?;
        let zip = dir.path().join("Flash.zip");
        let next = feed::download(&running, &zip, &progress).await?;
        let result = match next {
            feed::Availability::Current => Status::Current,
            feed::Availability::Pending(version) => Status::Pending(version),
            feed::Availability::Available(next) => {
                if !manual && !self.automatic() {
                    return Ok(Status::Skipped);
                }
                progress.send_replace(Progress::Verifying);
                install::apply(&self.bundle, &zip, &installed, &next, || {
                    progress.send_replace(Progress::Installing);
                })?;
                Status::Ready(next)
            }
        };
        let _ = fs::write(self.state.join("last-check"), b"");
        Ok(result)
    }
}

enum Status {
    Current,
    Pending(Version),
    Skipped,
    Busy,
    Ready(Version),
}

struct Updater {
    installation: Installation,
    runtime: Handle,
    phase: Phase,
}

impl Global for Updater {}

enum Phase {
    Idle,
    Working(Progress),
    Ready(Version),
}

pub(crate) struct UpdateCommand {
    pub title: String,
    pub enabled: bool,
}

impl Phase {
    fn command(&self) -> UpdateCommand {
        UpdateCommand {
            title: match self {
                Self::Idle => "Check for Updates…".into(),
                Self::Working(Progress::Downloading(_)) => "Downloading Flash…".into(),
                Self::Working(stage) => stage.label(),
                Self::Ready(version) => format!("Restart to Use Flash {version}…"),
            },
            enabled: !matches!(self, Self::Working(_)),
        }
    }
}

pub(crate) fn command(cx: &App) -> UpdateCommand {
    cx.try_global::<Updater>()
        .map_or(&Phase::Idle, |updater| &updater.phase)
        .command()
}

pub(crate) fn run_command(cx: &mut App) {
    // Read the current phase again in case a background check finished
    // while the palette was open. Prompts need the active window released.
    match cx.try_global::<Updater>().map(|updater| &updater.phase) {
        Some(Phase::Idle) => check(true, cx),
        Some(Phase::Working(_)) => {}
        Some(Phase::Ready(_)) => cx.defer(restart),
        None => cx.defer(|cx| {
            notice(
                cx,
                PromptLevel::Info,
                "Install Roder Flash to check for updates",
                "Move Roder Flash.app to /Applications or ~/Applications and open it from there.",
            );
        }),
    }
}

pub(super) fn start(runtime: Handle, cx: &mut App) {
    let (Some(home), Ok(exe)) = (std::env::home_dir(), std::env::current_exe()) else {
        return;
    };
    let Some(bundle) = install::installation(&exe, &home) else {
        return;
    };
    cx.set_global(Updater {
        installation: Installation {
            bundle,
            state: home.join("Library/Application Support/sh.roder.workspace/updates"),
        },
        runtime,
        phase: Phase::Idle,
    });
    cx.on_action(|_: &UpdateFlash, cx| run_command(cx));
    cx.on_action(|_: &AutomaticUpdates, cx| {
        let install = &cx.global::<Updater>().installation;
        if let Err(err) = install.toggle() {
            cx.defer(move |cx| {
                notice(
                    cx,
                    PromptLevel::Warning,
                    "Could not save automatic updates",
                    &err.to_string(),
                )
            });
        } else if install.automatic() {
            check(false, cx);
        }
        app_menu::refresh(cx);
    });
    cx.spawn(async |cx| {
        // Keep network and disk work off the first frame.
        cx.background_executor()
            .timer(Duration::from_secs(10))
            .await;
        loop {
            cx.update(|cx| check(false, cx));
            // last-check is shared across windows and is written *after* a
            // download completes. Poll the local timestamp more frequently.
            cx.background_executor()
                .timer(Duration::from_secs(15 * 60))
                .await;
        }
    })
    .detach();
}

pub(super) fn menu(items: &mut Vec<MenuItem>, cx: &App) {
    let Some(updater) = cx.try_global::<Updater>() else {
        return;
    };
    let command = updater.phase.command();
    items.push(MenuItem::action(command.title, UpdateFlash).disabled(!command.enabled));
    items.push(
        MenuItem::action("Automatic Updates", AutomaticUpdates)
            .checked(updater.installation.automatic()),
    );
    items.push(MenuItem::separator());
}

fn check(manual: bool, cx: &mut App) {
    let updater = cx.global_mut::<Updater>();
    if !matches!(updater.phase, Phase::Idle) || (!manual && !updater.installation.automatic()) {
        return;
    }
    let initial = if manual {
        Progress::Checking
    } else {
        Progress::Background
    };
    updater.phase = Phase::Working(initial);
    let (progress, mut receiver) = watch::channel(initial);
    let task = updater
        .runtime
        .spawn(updater.installation.clone().check(manual, progress));
    app_menu::refresh(cx);
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        while receiver.changed().await.is_ok() {
            let stage = *receiver.borrow_and_update();
            cx.update(|cx| {
                let updater = cx.global_mut::<Updater>();
                let same_stage = matches!(updater.phase, Phase::Working(Progress::Downloading(_)))
                    && matches!(stage, Progress::Downloading(_));
                updater.phase = Phase::Working(stage);
                if !same_stage { app_menu::refresh(cx); }
                cx.refresh_windows();
            });
        }
        let result = task
            .await
            .context("Update task stopped")
            .and_then(|value| value);
        cx.update(|cx| {
            cx.global_mut::<Updater>().phase = Phase::Idle;
            match result {
                Ok(Status::Ready(version)) => {
                    cx.global_mut::<Updater>().phase = Phase::Ready(version);
                    if manual {
                        restart(cx);
                    }
                }
                Ok(Status::Pending(version)) if manual => notice(
                    cx, PromptLevel::Info, "Flash update isn’t available yet",
                    &format!("Flash {version} has no Mac download yet. You’re running {VERSION}. Check again later."),
                ),
                Ok(Status::Current) if manual => notice(
                    cx,
                    PromptLevel::Info,
                    "Roder Flash is up to date",
                    &format!("You’re running Flash {VERSION}."),
                ),
                Ok(Status::Busy) if manual => notice(
                    cx,
                    PromptLevel::Info,
                    "Another window is checking for updates",
                    "Please try again in a moment.",
                ),
                Err(error) if manual => notice(
                    cx,
                    PromptLevel::Warning,
                    "Could not update Roder Flash",
                    &format!("{error:#}"),
                ),
                Err(error) => eprintln!("Flash update failed: {error:#}"),
                _ => {}
            }
            app_menu::refresh(cx);
            cx.refresh_windows();
        });
    })
    .detach();
}

fn notice(cx: &mut App, level: PromptLevel, title: &str, message: &str) {
    if let Some(window) = cx.active_window().or_else(|| cx.windows().first().copied()) {
        let _ = window.update(cx, |_, window, cx| {
            drop(window.prompt(level, title, Some(message), &[PromptButton::ok("OK")], cx));
        });
    }
}

fn restart(cx: &mut App) {
    let updater = cx.global::<Updater>();
    let Phase::Ready(version) = &updater.phase else {
        return;
    };
    let title = format!("Restart to use Roder Flash {version}?");
    let bundle = updater.installation.bundle.clone();
    if let Some(window) = cx.active_window().or_else(|| cx.windows().first().copied()) {
        let _ = window.update(cx, |_, window, cx| {
            let answer = window.prompt(PromptLevel::Info, &title,
                Some("This workspace will reopen. Active turns keep running. You can also use the update next time you open Flash."),
                &[PromptButton::ok("Restart Now"), PromptButton::cancel("Later")], cx);
            cx.spawn(async move |cx| {
                if let Ok(0) = answer.await {
                    cx.update(|cx| reopen(&bundle, cx));
                }
            }).detach();
        });
    }
}

// An explicit CLI resume ignores saved tabs, and reusing a recording
// path would truncate the transcript on restart.
fn restart_args(args: impl Iterator<Item = String>) -> Vec<String> {
    let mut original = args.peekable();
    let mut keep = Vec::new();
    while let Some(arg) = original.next() {
        match arg.as_str() {
            "resume" => {
                original.next_if(|s| !s.starts_with("--"));
            }
            "--record-api-transcript" => {
                original.next();
            }
            "--record-ui-frames" => {}
            s if s.starts_with("--record-api-transcript=") => {}
            "--config-dir" | "--model" | "--backend" | "--profile" | "--mode" => {
                keep.push(arg);
                keep.extend(original.next());
            }
            _ => keep.push(arg),
        }
    }
    keep
}

fn reopen(bundle: &Path, cx: &mut App) {
    // Launch Services can route an open request to another workspace. Start
    // the new client in this directory with this window's launch arguments.
    match std::process::Command::new(bundle.join(install::EXECUTABLE))
        .args(restart_args(std::env::args().skip(1)))
        .spawn()
    {
        Ok(_) => crate::shutdown::quit(cx),
        Err(error) => notice(
            cx,
            PromptLevel::Warning,
            "Could not restart Flash",
            &error.to_string(),
        ),
    }
}

#[cfg(test)]
mod tests;
