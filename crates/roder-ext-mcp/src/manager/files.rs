//! The files behind the manager: server configs, and which project servers the
//! user turned on or off.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Context;
use roder_api::mcp_servers::McpServerSource;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::definition::{self, Definition};
use crate::oauth::write_private;

/// What the user decided about one project server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Choice {
    pub enabled: bool,
    /// The definition that was approved.
    pub digest: String,
}

/// Choices per project config file, then per server. Kept in the user's folder:
/// a repository must not be able to approve its own servers.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Choices {
    #[serde(default)]
    projects: BTreeMap<PathBuf, BTreeMap<String, Choice>>,
}

pub(super) struct Files {
    pub user: PathBuf,
    pub project: Option<PathBuf>,
    choices: PathBuf,
}

impl Files {
    pub fn new(config_dir: &Path, workspace: Option<&Path>) -> Self {
        Self {
            user: config_dir.join("mcp.json"),
            project: workspace.map(|workspace| workspace.join(".mcp.json")),
            choices: config_dir.join("mcp-choices.json"),
        }
    }

    pub fn configs(&self) -> impl Iterator<Item = (McpServerSource, &Path)> {
        std::iter::once((McpServerSource::User, self.user.as_path())).chain(
            self.project
                .as_deref()
                .map(|path| (McpServerSource::Project, path)),
        )
    }

    /// The contents of every file, to notice a change.
    pub fn snapshot(&self) -> Vec<Option<Vec<u8>>> {
        self.configs()
            .map(|(_, path)| path)
            .chain([self.choices.as_path()])
            .map(|path| std::fs::read(path).ok())
            .collect()
    }

    fn read_choices(&self) -> anyhow::Result<Choices> {
        match std::fs::read(&self.choices) {
            Ok(raw) => serde_json::from_slice(&raw)
                .with_context(|| format!("read {}", self.choices.display())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Choices::default()),
            Err(error) => Err(error.into()),
        }
    }

    /// Unreadable choices count as none, which leaves project programs off.
    pub fn project_choices(&self) -> BTreeMap<String, Choice> {
        let Some(project) = &self.project else {
            return BTreeMap::new();
        };
        self.read_choices()
            .ok()
            .and_then(|mut choices| choices.projects.remove(&choice_key(project)))
            .unwrap_or_default()
    }

    pub fn set_choice(&self, name: &str, choice: Option<Choice>) -> anyhow::Result<()> {
        let project = self
            .project
            .as_ref()
            .context("there is no project folder")?;
        let mut choices = self.read_choices()?;
        let servers = choices.projects.entry(choice_key(project)).or_default();
        match choice {
            Some(choice) => servers.insert(name.to_string(), choice),
            None => servers.remove(name),
        };
        choices.projects.retain(|_, servers| !servers.is_empty());
        write_private(&self.choices, &serde_json::to_vec_pretty(&choices)?)
    }
}

/// Symlinked folders are the same project.
fn choice_key(project_file: &Path) -> PathBuf {
    let folder = project_file.parent().unwrap_or(project_file);
    std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf())
}

/// `None` when the file does not exist.
pub(super) fn read_servers(
    source: McpServerSource,
    path: &Path,
) -> anyhow::Result<Option<Vec<Definition>>> {
    match std::fs::read_to_string(path) {
        Ok(raw) if raw.trim().is_empty() => Ok(Some(Vec::new())),
        Ok(raw) => definition::parse(&raw, source, path).map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Edits the server map of a config file, keeping everything else in it.
pub(super) fn edit_servers(
    path: &Path,
    edit: impl FnOnce(&mut Map<String, Value>) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let raw = match std::fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
    };
    let mut root: Value = if raw.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(&raw)
            .with_context(|| format!("{} is not valid JSON; fix it first", path.display()))?
    };
    let root_map = root
        .as_object_mut()
        .with_context(|| format!("{} must hold a JSON object", path.display()))?;
    let key = if !root_map.contains_key("mcpServers") && root_map.contains_key("servers") {
        "servers"
    } else {
        "mcpServers"
    };
    let servers = root_map
        .entry(key)
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .with_context(|| format!("\"{key}\" in {} must be an object", path.display()))?;
    edit(servers)?;
    let text = serde_json::to_vec_pretty(&root)?;
    write_private(path, &text).with_context(|| format!("write {}", path.display()))
}
