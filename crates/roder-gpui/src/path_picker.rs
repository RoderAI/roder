//! System panels normally handle path selection. If AppKit's panel service
//! can't start, keep the choice in Flash, including during first launch.
mod browser;
#[cfg(test)]
mod tests;

use crate::theme::ChromeColors;
use gpui::{prelude::*, *};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    Startup,
    Projects,
    Attachments,
}

impl Purpose {
    fn title(self) -> &'static str {
        match self {
            Self::Startup | Self::Projects => "Open workspace in Roder Flash",
            Self::Attachments => "Add files",
        }
    }

    fn options(self) -> PathPromptOptions {
        PathPromptOptions {
            files: self == Self::Attachments,
            directories: self != Self::Attachments,
            multiple: self != Self::Startup,
            prompt: Some(self.title().into()),
        }
    }

    fn accepts(self, path: &Path) -> bool {
        if self == Self::Attachments {
            path.is_file()
        } else {
            path.is_dir()
        }
    }
}

// An update can replace the signed bundle while this workspace is still
// running. Don't wait for the out-of-process panel service to time out when
// the executable at the launch path is no longer the one we started with.
#[cfg(target_os = "macos")]
#[derive(PartialEq, Eq)]
struct LaunchImage(PathBuf, u64, u64);

#[cfg(target_os = "macos")]
impl Global for LaunchImage {}

#[cfg(target_os = "macos")]
impl LaunchImage {
    fn at(path: PathBuf) -> Option<Self> {
        use std::os::unix::fs::MetadataExt;
        let meta = path.metadata().ok()?;
        Some(Self(path, meta.dev(), meta.ino()))
    }

    fn unchanged(&self) -> bool {
        Self::at(self.0.clone()).as_ref() == Some(self)
    }
}

pub(crate) fn init(_cx: &mut App) {
    #[cfg(target_os = "macos")]
    if let Some(image) = std::env::current_exe().ok().and_then(LaunchImage::at) {
        _cx.set_global(image);
    }
}

struct UseFlashPicker;
impl Global for UseFlashPicker {}

fn use_system(cx: &App) -> bool {
    #[cfg(target_os = "macos")]
    if cx
        .try_global::<LaunchImage>()
        .is_some_and(|image| !image.unchanged())
    {
        return false;
    }
    !cx.has_global::<UseFlashPicker>()
}

pub(crate) fn prompt(
    purpose: Purpose,
    base: Option<PathBuf>,
    colors: ChromeColors,
    cx: &mut App,
) -> Task<Option<Vec<PathBuf>>> {
    let panel = use_system(cx).then(|| cx.prompt_for_paths(purpose.options()));
    cx.spawn(async move |cx| {
        if let Some(panel) = panel {
            match panel.await {
                // A normal Cancel is a successful response with no selection.
                Ok(Ok(selection)) => return selection,
                Ok(Err(err)) => eprintln!("Flash system picker unavailable: {err}"),
                Err(err) => eprintln!("Flash system picker disconnected: {err}"),
            }
            cx.update(|cx| cx.set_global(UseFlashPicker));
        }
        let (send, receive) = tokio::sync::oneshot::channel();
        let bounds = cx.update(|cx| Bounds::centered(None, size(px(540.), px(424.)), cx));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(purpose.title().into()),
                ..Default::default()
            }),
            kind: if purpose == Purpose::Startup {
                WindowKind::Normal
            } else {
                WindowKind::Dialog
            },
            window_min_size: Some(size(px(360.), px(260.))),
            ..Default::default()
        };
        let start = base
            .or_else(std::env::home_dir)
            .unwrap_or_else(|| PathBuf::from("/"));
        if let Err(err) = cx
            .open_window(options, move |w, cx| {
                cx.new(|cx| browser::Browser::new(purpose, start, colors, send, w, cx))
            })
            .await
        {
            eprintln!("Could not open the Flash picker: {err}");
            return None;
        }
        receive.await.ok()
    })
}

struct Entry {
    name: String,
    path: PathBuf,
    directory: bool,
}

fn entries(path: &Path, purpose: Purpose, hidden: bool) -> std::io::Result<Vec<Entry>> {
    let mut items = Vec::new();
    for item in std::fs::read_dir(path)?.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        if !hidden && name.starts_with('.') {
            continue;
        }
        let path = item.path();
        let directory = path.is_dir();
        if directory || (purpose == Purpose::Attachments && path.is_file()) {
            items.push(Entry {
                name,
                path,
                directory,
            });
        }
    }
    items.sort_by_cached_key(|item| (!item.directory, item.name.to_lowercase()));
    Ok(items)
}

fn pasted_path(text: &str, directory: &Path, home: Option<&Path>) -> PathBuf {
    let path = Path::new(text.trim_end_matches(['\r', '\n']));
    if let Some(home) = home
        && let Ok(tail) = path.strip_prefix("~")
    {
        return home.join(tail);
    }
    directory.join(path)
}

fn validated(purpose: Purpose, paths: Vec<PathBuf>) -> Result<Vec<PathBuf>, &'static str> {
    if purpose == Purpose::Startup && paths.len() > 1 {
        return Err("Choose one folder to get started.");
    }
    if paths.is_empty() || !paths.iter().all(|p| purpose.accepts(p)) {
        return Err(if purpose == Purpose::Attachments {
            "Choose existing files to attach."
        } else {
            "Choose an existing project folder."
        });
    }
    Ok(paths)
}
