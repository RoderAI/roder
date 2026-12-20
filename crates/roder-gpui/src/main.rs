#![cfg_attr(windows, windows_subsystem = "windows")]

mod app_menu;
mod clipboard;
mod composer;
mod conversation;
mod details;
mod icons;
mod images;
mod input;
mod markdown;
mod motion;
mod palette;
mod panels;
mod path_picker;
mod selection;
mod session;
mod shutdown;
mod text_input;
mod theme;
mod thumbnails;
mod titlebar;
mod tool_rows;
mod typography;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod updates;
#[cfg(windows)]
mod windows_console;
mod workspace;

use gpui::{App, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use workspace::Workspace;

fn main() -> anyhow::Result<()> {
    let mut raw = std::env::args().skip(1).collect::<Vec<_>>();
    #[cfg(windows)]
    if !matches!(
        raw.first().map(String::as_str),
        Some("--version" | "-V" | "--help" | "-h")
    ) {
        windows_console::prepare();
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    let reload = updates::reload::receive(&mut raw)?;
    let explicit_project = raw.first().is_some_and(|arg| !arg.starts_with('-'));
    match raw.first().map(String::as_str) {
        Some("app-server") => return roder::run(),
        Some("--version" | "-V") => {
            println!("roder-flash {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--help" | "-h") => {
            println!(
                "Roder Flash — open a project in the native workspace

Usage: roder-flash [PROJECT] [OPTIONS]
       roder flash [PROJECT] [OPTIONS]

PROJECT defaults to the current directory.
Flash always runs in Bypass mode. Tools run without Roder approval prompts.

  --model <backend/provider/model>  Select a model
  --backend <id>                   Select an agent backend
  --config-dir <path>              Set the configuration directory
  -h, --help                       Show help
  -V, --version                    Print the Flash version"
            );
            return Ok(());
        }
        Some(project) if !project.starts_with('-') => {
            std::env::set_current_dir(project)
                .map_err(|err| anyhow::anyhow!("Cannot open project {project}: {err}"))?;
            raw.remove(0);
        }
        _ => {}
    }
    let args = roder::prepare_native_args(&raw)?;
    // Explorer starts the portable app in bin, Launch Services at /.
    // Restore a workspace only when no explicit project was supplied.
    let recent = roder_config::config_dir().join("desktop/last-workspace.json");
    let cwd = std::env::current_dir()?;
    let desktop_launch = std::env::current_exe()?.parent().is_some_and(|p| {
        (p.ends_with("Contents/MacOS") && cwd == std::path::Path::new("/"))
            || (cfg!(windows) && p.ends_with("bin") && p == cwd)
    });
    if !explicit_project && desktop_launch {
        let last = std::fs::read(&recent)
            .ok()
            .and_then(|data| serde_json::from_slice::<std::path::PathBuf>(&data).ok());
        if let Some(path) = last.filter(|p| p.is_dir()) {
            std::env::set_current_dir(path)?;
        } else {
            gpui_platform::application()
                .with_quit_mode(gpui::QuitMode::Explicit)
                .run(|cx| {
                    path_picker::init(cx);
                    app_menu::install(cx);
                    cx.activate(true);
                    let paths = path_picker::prompt(
                        path_picker::Purpose::Startup,
                        None,
                        theme::ChromeColors::new(None),
                        cx,
                    );
                    cx.spawn(async move |cx| {
                        if let Some(paths) = paths.await
                            && let Some(path) = paths.first()
                        {
                            let child = std::env::current_exe().and_then(|exe| {
                                std::process::Command::new(exe)
                                    .arg(path)
                                    .args(std::env::args_os().skip(1))
                                    .spawn()
                            });
                            if let Err(err) = child {
                                eprintln!("Could not open the selected Flash workspace: {err}");
                            }
                        }
                        cx.update(|cx| cx.quit());
                    })
                    .detach();
                });
            return Ok(());
        }
    }
    let dir = roder::desktop_workspace_dir()?;
    if let Some(parent) = recent.parent() {
        std::fs::create_dir_all(parent)?;
        let file = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer(file.as_file(), &std::env::current_dir()?)?;
        file.persist(recent)?;
    }
    let recording = roder::DesktopRecording::from_args(&args)?;
    let saved = crate::session::SavedSession::read(&dir)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .thread_stack_size(32 * 1024 * 1024)
        .enable_all()
        .build()?;
    let handle = runtime.handle().clone();
    run_workspace(move |cx: &mut App| {
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        updates::start(handle.clone(), raw, cx);
        path_picker::init(cx);
        app_menu::install(cx);
        shutdown::install(cx);
        // Allow native UI tests to target their own window without
        // taking keyboard focus from another application.
        let focus = std::env::var_os("RODER_FLASH_BACKGROUND").is_none();
        let bounds = Bounds::centered(None, size(px(1080.), px(720.)), cx);
        let bounds = WindowBounds::Windowed(bounds);
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        let (focus, bounds) = reload.as_ref().map_or((focus, bounds), |r| r.window());
        let opening = cx.open_window(
            WindowOptions {
                focus,
                window_bounds: Some(bounds),
                titlebar: Some(titlebar::options()),
                ..Default::default()
            },
            move |window, cx| {
                cx.new(|cx| Workspace::new(args, handle, dir, saved, recording, window, cx))
            },
        );
        cx.spawn(async move |cx| match opening.await {
            Ok(_) =>
            {
                #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
                if let Some(reload) = reload {
                    reload.ready();
                }
            }
            Err(err) => {
                eprintln!("Could not open the Flash workspace: {err}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        if focus {
            cx.activate(true);
        }
    })
}

#[cfg(not(target_os = "linux"))]
fn run_workspace(open: impl FnOnce(&mut App) + 'static) -> anyhow::Result<()> {
    gpui_platform::application()
        .with_quit_mode(gpui::QuitMode::Explicit)
        .run(open);
    Ok(())
}

#[cfg(target_os = "linux")]
fn run_workspace(open: impl FnOnce(&mut App) + 'static) -> anyhow::Result<()> {
    use gpui::{GraphicalEnvironment, WindowingModes, WindowingRequest};
    use std::{cell::Cell, rc::Rc};

    // GPUI panics on a failed initial connection. Request the display before
    // opening any windows so a stale display address returns an ordinary error.
    let mut environment = GraphicalEnvironment::detect();
    environment.activation_token = std::env::var("XDG_ACTIVATION_TOKEN").ok();
    let failure = Rc::new(Cell::new(None));
    let startup_error = failure.clone();
    gpui_platform::linux(WindowingModes::all())
        .with_windowing(WindowingRequest::Headless)
        .with_quit_mode(gpui::QuitMode::Explicit)
        .run(move |cx| {
            let display = cx.request_windowing(WindowingRequest::Windowed(environment));
            cx.spawn(async move |cx| match display.await {
                Ok(()) => cx.update(open),
                Err(error) => {
                    startup_error.set(Some(
                        error.context("Could not connect Roder Flash to the Linux desktop"),
                    ));
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
    failure.take().map_or(Ok(()), Err)
}
