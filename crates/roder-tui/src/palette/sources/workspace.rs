use std::path::{Path, PathBuf};

use roder_protocol::{AgentDescriptor, Item, Thread};

use super::super::{PaletteAction, PaletteItem, StaticPaletteSource};
use super::short_id;

const MAX_FILE_SOURCE_ENTRIES: usize = 500;

pub fn thread_source(threads: &[Thread]) -> StaticPaletteSource {
    StaticPaletteSource::new(
        "threads",
        "Threads",
        threads
            .iter()
            .map(|thread| {
                let short_id = short_id(&thread.id).to_string();
                let title = thread
                    .name
                    .clone()
                    .filter(|title| !title.trim().is_empty())
                    .or_else(|| (!thread.preview.trim().is_empty()).then(|| thread.preview.clone()))
                    .unwrap_or_else(|| format!("Thread {short_id}"));
                let message_count = thread
                    .turns
                    .as_deref()
                    .unwrap_or_default()
                    .iter()
                    .flat_map(|turn| turn.items.iter())
                    .filter(|item| {
                        matches!(item, Item::UserMessage { .. } | Item::AgentMessage { .. })
                    })
                    .count();
                let subtitle = Some(format!("{} - {} messages", thread.cwd, message_count));
                (
                    PaletteItem {
                        id: thread.id.clone(),
                        title,
                        subtitle,
                        keywords: vec![
                            thread.id.clone(),
                            thread.model_provider.clone(),
                            thread.model.clone(),
                            thread.cwd.clone(),
                        ],
                        icon: Some('#'),
                    },
                    PaletteAction::SwitchThread(thread.id.clone()),
                )
            })
            .collect(),
    )
}

pub fn agent_source(agents: &[AgentDescriptor]) -> StaticPaletteSource {
    StaticPaletteSource::new(
        "agents",
        "Agents",
        agents
            .iter()
            .map(|agent| {
                (
                    PaletteItem {
                        id: agent.agent_type.clone(),
                        title: agent.agent_type.clone(),
                        subtitle: Some(agent.description.clone()),
                        keywords: agent
                            .tools
                            .iter()
                            .cloned()
                            .chain(agent.model.clone())
                            .collect(),
                        icon: Some('@'),
                    },
                    PaletteAction::InsertComposerText(format!(
                        "Use the {} subagent to ",
                        agent.agent_type
                    )),
                )
            })
            .collect(),
    )
}

pub fn file_source(root: &Path) -> StaticPaletteSource {
    StaticPaletteSource::new(
        "files",
        "Files",
        workspace_file_paths(root)
            .into_iter()
            .map(|path| {
                let title = path.clone();
                (
                    PaletteItem {
                        id: format!("file:{path}"),
                        title,
                        subtitle: Some("Insert file mention".to_string()),
                        keywords: vec![path.clone(), file_name_keyword(&path)],
                        icon: Some('@'),
                    },
                    PaletteAction::InsertComposerText(format!("@{path} ")),
                )
            })
            .collect(),
    )
}

fn workspace_file_paths(root: &Path) -> Vec<String> {
    let mut paths = git_tracked_files(root).unwrap_or_else(|| walked_files(root));
    paths.sort();
    paths.dedup();
    paths.truncate(MAX_FILE_SOURCE_ENTRIES);
    paths
}

fn git_tracked_files(root: &Path) -> Option<Vec<String>> {
    let output = std::process::Command::new("git")
        .args(["ls-files", "--cached", "--others", "--exclude-standard"])
        .current_dir(root)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let files = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .take(MAX_FILE_SOURCE_ENTRIES)
        .map(str::to_string)
        .collect::<Vec<_>>();
    (!files.is_empty()).then_some(files)
}

fn walked_files(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if files.len() >= MAX_FILE_SOURCE_ENTRIES {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if should_skip_file_source_path(&name) {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                files.push(relative_file_source_path(root, &path));
                if files.len() >= MAX_FILE_SOURCE_ENTRIES {
                    break;
                }
            }
        }
    }
    files
}

fn should_skip_file_source_path(name: &str) -> bool {
    matches!(
        name,
        ".git" | "target" | "node_modules" | ".DS_Store" | ".roder"
    )
}

fn relative_file_source_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn file_name_keyword(path: &str) -> String {
    PathBuf::from(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
        .to_string()
}
