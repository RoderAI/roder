//! Shared between the native project panel and its host-executed tools.
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
mod store;
pub use store::{Board, Issue, Store};

const LIMIT: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Canvas {
    pub version: u32,
    pub revision: u64,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub id: String,
    pub title: String,
    pub content: Content,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Content {
    Heading,
    Note { text: String },
    Decision { reason: String },
    Issue { issue: i64 },
    Metric { value: String, unit: String },
    Thread { thread: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Todo,
    Doing,
    Blocked,
    Done,
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            version: 1,
            revision: 0,
            blocks: vec![Block {
                id: "brief".into(),
                title: "Project brief".into(),
                content: Content::Note {
                    text: "What are we building?".into(),
                },
            }],
        }
    }
}

impl Canvas {
    pub fn put(&mut self, block: Block) {
        if let Some(old) = self.blocks.iter_mut().find(|b| b.id == block.id) {
            *old = block;
        } else {
            self.blocks.push(block);
        }
    }

    fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "Unsupported canvas version");
        let mut ids = HashSet::new();
        ensure!(self.blocks.len() <= 500, "Too many blocks");
        for block in &self.blocks {
            ensure!(
                !block.id.trim().is_empty()
                    && ids.insert(&block.id)
                    && !block.title.trim().is_empty(),
                "Each block needs a unique ID and title"
            );
        }
        Ok(())
    }
}

pub fn path(root: &Path) -> Result<PathBuf> {
    let mut dir = root.to_path_buf();
    for component in [".roder", "project"] {
        dir.push(component);
        if !dir.try_exists()? {
            match fs::create_dir(&dir) {
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e.into()),
                _ => {}
            }
        }
        ensure!(
            dir.symlink_metadata()?.is_dir(),
            "Expected a real directory: {}",
            dir.display()
        );
    }
    let file = dir.join("canvas.json");
    if !file.try_exists()? {
        let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
        serde_json::to_writer_pretty(&mut temp, &Canvas::default())?;
        if let Err(e) = temp.persist_noclobber(&file)
            && e.error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(e.error.into());
        }
    }
    let meta = file.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= LIMIT as u64,
        "Expected a regular canvas.json under 256 KiB"
    );
    Ok(file)
}

pub fn read(root: &Path) -> Result<Canvas> {
    let canvas: Canvas = serde_json::from_slice(&fs::read(path(root)?)?)?;
    canvas.validate()?;
    Ok(canvas)
}

pub fn save(root: &Path, mut canvas: Canvas) -> Result<Canvas> {
    canvas.validate()?;
    let expected = canvas.revision;
    canvas.revision = expected.checked_add(1).context("Revision exceeded")?;
    let bytes = serde_json::to_vec_pretty(&canvas)?;
    ensure!(bytes.len() <= LIMIT, "Canvas exceeds 256 KiB");
    let file = path(root)?;
    let dir = file.parent().context("Missing project directory")?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(&bytes)?;
    let _lock = tempfile::Builder::new()
        .prefix(".saving")
        .rand_bytes(0)
        .tempfile_in(dir)
        .context("Canvas busy; retry after refreshing")?;
    ensure!(
        read(root)?.revision == expected,
        "Canvas changed; refresh before editing"
    );
    temp.persist(file)?;
    Ok(canvas)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edits_are_local_and_stale_edits_fail() -> Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        let mut doc = read(root)?;
        doc.put(Block {
            id: "one".into(),
            title: "Ship".into(),
            content: Content::Issue { issue: 1 },
        });
        let saved = save(root, doc.clone())?;
        assert!(save(root, doc).is_err());
        assert_eq!(read(root)?, saved);
        assert_eq!(saved.revision, 1);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn refuses_redirected_project() -> Result<()> {
        let root = tempfile::tempdir()?;
        std::os::unix::fs::symlink(root.path(), root.path().join(".roder"))?;
        assert!(read(root.path()).is_err());
        Ok(())
    }
}
