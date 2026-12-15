use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Target {
    Local(PathBuf),
    Ssh(String),
}

impl Target {
    pub fn local(path: PathBuf) -> Self {
        Self::Local(path.canonicalize().unwrap_or(path))
    }

    pub fn label(&self) -> String {
        match self {
            Self::Local(path) => path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned(),
            Self::Ssh(host) => {
                let dest = host
                    .strip_prefix("ssh://")
                    .or_else(|| host.strip_prefix("boat://"))
                    .or_else(|| host.strip_prefix("computesdk://"))
                    .unwrap_or(host)
                    .trim_end_matches('/');
                if let Some((server, path)) = dest.split_once('/') {
                    format!(
                        "{} · {}",
                        path.rsplit('/').next().unwrap_or(path),
                        server.trim_end_matches(':')
                    )
                } else {
                    dest.to_owned()
                }
            }
        }
    }

    pub fn detail(&self) -> String {
        match self {
            Self::Local(path) => path.display().to_string(),
            Self::Ssh(host) if host.starts_with("computesdk://") => {
                format!("ComputeSDK · {}", &host[13..])
            }
            Self::Ssh(host) if host.starts_with("boat://") => format!("Boat · {}", &host[7..]),
            Self::Ssh(host) => format!("SSH · {host}"),
        }
    }
}

/// An unseen thread has no baseline yet. An observed empty thread does, so
/// its first turn can finish while Flash is detached.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Completion {
    #[default]
    Unknown,
    Seen(Option<String>),
    Unread(String),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TranscriptSize {
    pub width: u32,
    pub height: u32,
    pub messages: usize,
    pub partial: bool,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedTab {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcript_size: Option<TranscriptSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
    #[serde(default)]
    pub selected: bool,
    pub thread: String,
    pub backend: String,
    #[serde(default)]
    pub completion: Completion,
    #[serde(default)]
    pub location: roder_tui::NativeTabLocation,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub draft: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<std::path::PathBuf>,
}

impl SavedTab {
    pub fn has_draft(&self) -> bool {
        !self.draft.is_empty() || !self.images.is_empty()
    }

    pub fn belongs_to(&self, target: &Target) -> bool {
        match target {
            Target::Local(folder) => self.host.is_none() && self.folder.as_ref() == Some(folder),
            Target::Ssh(host) => self.host.as_ref() == Some(host),
        }
    }

    pub fn target(&self, launch: &Target) -> Target {
        if let Some(host) = &self.host {
            Target::Ssh(host.clone())
        } else {
            self.folder
                .clone()
                .map(Target::Local)
                .unwrap_or_else(|| launch.clone())
        }
    }
}

#[derive(Default, Serialize, Deserialize, PartialEq)]
pub struct SavedSession {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<String>,
    pub tabs: Vec<SavedTab>,
    pub active: usize,
    /// Split leaves index this snapshot's tabs, never runtime controller IDs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub panes: Vec<crate::workspace::PaneLayout>,
    /// Project addresses stay stable across tab reordering and new daemon sessions.
    #[serde(default)]
    pub open_sidebars: Vec<Target>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub closed: Vec<SavedTab>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drafts: Vec<SavedTab>,
}
impl SavedSession {
    pub fn read(dir: &Path) -> Result<Self> {
        match fs::read(dir.join("tabs.json")) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }
    pub fn save(&self, dir: &Path) -> Result<()> {
        save_json(dir, "tabs.json", self)
    }
}

pub(crate) fn save_json(dir: &Path, name: &str, value: &impl Serialize) -> Result<()> {
    fs::create_dir_all(dir)?;
    let file = tempfile::NamedTempFile::new_in(dir)?;
    // Draft saves run on the UI thread. Batch serde's small writes before
    // atomically replacing the previous session.
    {
        let mut writer = BufWriter::new(file.as_file());
        serde_json::to_writer(&mut writer, value)?;
        writer.flush()?;
    }
    file.persist(dir.join(name))?;
    Ok(())
}

/// Shared across windows. Store only project addresses here. Drafts and
/// attached threads belong to the window that opened them.
pub fn bookmarks(dir: &Path) -> Result<Vec<Target>> {
    match fs::read(dir.join("bookmarks.json")) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.into()),
    }
}

pub fn set_bookmark(dir: &Path, target: Target, enabled: bool) -> Result<Vec<Target>> {
    let mut saved = bookmarks(dir)?;
    saved.retain(|entry| entry != &target);
    if enabled {
        saved.push(target);
    }
    save_json(dir, "bookmarks.json", &saved)?;
    Ok(saved)
}
