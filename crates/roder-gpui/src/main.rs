mod app_menu;
mod composer;
mod conversation;
mod icons;
mod images;
mod input;
mod markdown;
mod motion;
mod palette;
mod panels;
mod selection;
mod session;
mod text_input;
mod theme;
mod thumbnails;
mod titlebar;
mod tool_rows;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod updates;
mod workspace;

use gpui::{App, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use workspace::Workspace;

fn main() -> anyhow::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("app-server") {
        return roder::run();
    }
    let args = roder::prepare_native_args(&std::env::args().skip(1).collect::<Vec<_>>())?;
    // Launch Services starts an application bundle at /. Restore the workspace
    // before starting a runtime, or let a first-time user choose a directory.
    let recent = roder_config::config_dir().join("desktop/last-workspace.json");
    let bundled = std::env::current_exe()?
        .parent()
        .is_some_and(|p| p.ends_with("Contents/MacOS"));
    if bundled && std::env::current_dir()? == std::path::Path::new("/") {
        let last = std::fs::read(&recent)
            .ok()
            .and_then(|data| serde_json::from_slice::<std::path::PathBuf>(&data).ok());
        if let Some(path) = last.filter(|p| p.is_dir()) {
            std::env::set_current_dir(path)?;
        } else {
            gpui_platform::application().run(|cx| {
                app_menu::install(cx);
                cx.activate(true);
                let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some("Open workspace in Roder Flash".into()),
                });
                cx.spawn(async move |cx| {
                    if let Ok(Ok(Some(paths))) = paths.await
                        && let Some(path) = paths.first()
                    {
                        std::process::Command::new(std::env::current_exe()?)
                            .args(std::env::args_os().skip(1))
                            .current_dir(path)
                            .spawn()?;
                    }
                    cx.update(|cx| cx.quit());
                    anyhow::Ok(())
                })
                .detach_and_log_err(cx);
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
    gpui_platform::application().run(move |cx: &mut App| {
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        updates::start(handle.clone(), cx);
        app_menu::install(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1080.), px(720.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(titlebar::options()),
                ..Default::default()
            },
            move |window, cx| {
                cx.new(|cx| Workspace::new(args, handle, dir, saved, recording, window, cx))
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
    Ok(())
}
