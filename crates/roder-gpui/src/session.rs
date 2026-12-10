use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedTab {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    pub thread: String,
    pub backend: String,
    #[serde(default)]
    pub location: roder_tui::NativeTabLocation,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub draft: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<std::path::PathBuf>,
}
#[derive(Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedSession {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<String>,
    pub tabs: Vec<SavedTab>,
    pub active: usize,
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
        fs::create_dir_all(dir)?;
        let file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(file.as_file(), self)?;
        file.persist(dir.join("tabs.json"))?;
        Ok(())
    }
}
