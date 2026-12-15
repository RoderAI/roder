//! Keep the old client alive until its replacement opens a native window.
//! A private socket on stdin belongs only to these two UI processes.
use super::{Phase, Updater, install, notice, reload_args};
use crate::Workspace;
use anyhow::{Context, Result};
use gpui::{App, Bounds, Pixels, PromptLevel, WindowBounds};
use std::{
    io::{Read, Write},
    net::Shutdown,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
    process::{Command, Stdio},
    time::Duration,
};

const FLAG: &str = "--flash-reload";
const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(serde::Serialize, serde::Deserialize)]
enum Placement {
    Normal(Bounds<Pixels>),
    Maximized(Bounds<Pixels>),
    Fullscreen(Bounds<Pixels>),
}

pub(crate) struct Incoming {
    socket: UnixStream,
    focus: bool,
    placement: Placement,
}

pub(crate) fn receive(args: &mut Vec<String>) -> Result<Option<Incoming>> {
    if !args.first().is_some_and(|a| a == FLAG) {
        return Ok(None);
    }
    args.remove(0);
    let socket = UnixStream::from(std::io::stdin().as_fd().try_clone_to_owned()?);
    socket.set_read_timeout(Some(TIMEOUT))?;
    let (focus, placement) = serde_json::from_reader(&socket)?;
    Ok(Some(Incoming {
        socket,
        focus,
        placement,
    }))
}

impl Incoming {
    pub(crate) fn window(&self) -> (bool, WindowBounds) {
        (
            self.focus,
            match self.placement {
                Placement::Normal(b) => WindowBounds::Windowed(b),
                Placement::Maximized(b) => WindowBounds::Maximized(b),
                Placement::Fullscreen(b) => WindowBounds::Fullscreen(b),
            },
        )
    }

    pub(crate) fn ready(mut self) {
        let _ = self.socket.write_all(b"1");
    }
}

pub(super) fn schedule(manual: bool, cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut first = manual;
        loop {
            // A manual download can also finish in the middle of typing.
            if cx.update(|cx| {
                if cx.global::<Updater>().last_key.elapsed() < Duration::from_secs(2) {
                    return false;
                }
                attempt(std::mem::take(&mut first), cx)
            }) {
                break;
            }
            cx.background_executor().timer(Duration::from_secs(2)).await;
        }
    })
    .detach();
}

// Return false only for temporary conditions. Failures leave Reload in the menu.
pub(super) fn attempt(manual: bool, cx: &mut App) -> bool {
    let updater = cx.global::<Updater>();
    let Phase::Ready(version) = &updater.phase else {
        return true;
    };
    let version = version.clone();
    let Some(handle) = cx
        .windows()
        .into_iter()
        .find_map(|w| w.downcast::<Workspace>())
    else {
        return true;
    };
    let result = handle
        .update(cx, |app, window, cx| -> Result<_> {
            if window.has_active_prompt() || !app.prepare_reload()? {
                return Ok(None);
            }
            let placement = match window.window_bounds() {
                WindowBounds::Windowed(b) => Placement::Normal(b),
                WindowBounds::Maximized(b) => Placement::Maximized(b),
                WindowBounds::Fullscreen(b) => Placement::Fullscreen(b),
            };
            let updater = cx.global::<Updater>();
            let (mut socket, child) = UnixStream::pair()?;
            socket.set_read_timeout(Some(TIMEOUT))?;
            serde_json::to_writer(&socket, &(window.is_window_active(), placement))?;
            socket.shutdown(Shutdown::Write)?;
            let mut process = Command::new(updater.installation.bundle.join(install::EXECUTABLE))
                .arg(FLAG)
                .arg(std::env::current_dir()?)
                .args(reload_args(updater.args.iter().cloned()))
                .stdin(Stdio::from(OwnedFd::from(child)))
                .spawn()?;
            Ok(Some(updater.runtime.spawn_blocking(
                move || -> Result<()> {
                    let mut ack = [0];
                    if let Err(err) = socket.read_exact(&mut ack) {
                        let _ = process.kill();
                        let _ = process.wait();
                        return Err(err).context("The updated window did not open");
                    }
                    Ok(())
                },
            )))
        })
        .and_then(|v| v);
    match result {
        Ok(None) => {
            if manual {
                notice(
                    cx,
                    PromptLevel::Info,
                    "Flash update installed",
                    "Flash will reload when tabs are ready, edits are finished and terminals are closed. Recordings continue until you quit.",
                );
            }
            return false;
        }
        Err(error) => failed(cx, error),
        Ok(Some(task)) => {
            cx.global_mut::<Updater>().phase = Phase::Working(super::Progress::Reloading);
            crate::app_menu::refresh(cx);
            cx.refresh_windows();
            cx.spawn(async move |cx| {
                let result = task.await.context("Reload task stopped").and_then(|v| v);
                cx.update(|cx| match result {
                    Ok(()) => crate::shutdown::quit(cx),
                    Err(error) => {
                        cx.global_mut::<Updater>().phase = Phase::Ready(version);
                        crate::app_menu::refresh(cx);
                        cx.refresh_windows();
                        failed(cx, error);
                    }
                });
            })
            .detach();
        }
    }
    true
}

fn failed(cx: &mut App, error: anyhow::Error) {
    notice(
        cx,
        PromptLevel::Warning,
        "Could not reload Flash",
        &format!("{error:#}"),
    );
}
