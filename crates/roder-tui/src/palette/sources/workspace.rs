use std::path::{Path, PathBuf};

use roder_protocol::{AgentDescriptor, Item, Thread};

use super::super::{PaletteAction, PaletteItem, StaticPaletteSource};
use super::short_id;

const MAX_FILE_SOURCE_ENTRIES: usize = 500;

pub fn thread_source(threads: &[Thread]) -> StaticPaletteSource {
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    // Keep both workspaces and their conversations in most-recent-first order.
    let mut workspace_order = std::collections::HashMap::new();
    let mut grouped = threads.iter().collect::<Vec<_>>();
    for (index, thread) in threads.iter().enumerate() {
        workspace_order.entry(thread.cwd.as_str()).or_insert(index);
    }
    grouped.sort_by_key(|thread| workspace_order[thread.cwd.as_str()]);
    StaticPaletteSource::new(
        "threads",
        "Threads",
        grouped
            .into_iter()
            .map(|thread| {
                let short_id = short_id(&thread.id).to_string();
                let title = thread
                    .name
                    .clone()
                    .filter(|title| !title.trim().is_empty())
                    .or_else(|| (!thread.preview.trim().is_empty()).then(|| thread.preview.clone()))
                    .unwrap_or_else(|| format!("Thread {short_id}"));
                let subtitle = thread_subtitle(thread, &title, now);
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

fn thread_subtitle(thread: &Thread, title: &str, now: i64) -> Option<String> {
    let mut parts = Vec::new();
    if !thread.cwd.is_empty() {
        parts.push(file_name_keyword(&thread.cwd));
    }
    if thread.status.active_turn_id.is_some() {
        parts.push("Running".into());
    } else if thread.updated_at > 0 {
        parts.push(match now.saturating_sub(thread.updated_at) {
            seconds if seconds < 60 => "Just now".into(),
            seconds if seconds < 3600 => format!("{}m ago", seconds / 60),
            seconds if seconds < 86400 => format!("{}h ago", seconds / 3600),
            seconds => format!("{}d ago", seconds / 86400),
        });
    }
    // thread/list normally returns only metadata. A supplied turn page may
    // contain just the tail of a much longer conversation.
    let messages = thread
        .turns
        .iter()
        .flatten()
        .flat_map(|turn| &turn.items)
        .filter_map(|item| match item {
            Item::UserMessage { text, .. } | Item::AgentMessage { text, .. } => Some(text.as_str()),
            _ => None,
        });
    let count = thread
        .message_count
        .filter(|n| *n > 0)
        .map_or_else(|| messages.clone().count(), |n| n as usize);
    match count {
        0 => {}
        1 => parts.push("1 message".into()),
        _ => parts.push(format!("{count} messages")),
    }
    if let Some(preview) = messages
        .rev()
        .chain([thread.preview.as_str()])
        .map(str::trim)
        .find(|s| !s.is_empty() && *s != title.trim() && *s != "Untitled thread")
    {
        let snippet: String = preview.chars().take(120).collect();
        parts.push(snippet.split_whitespace().collect::<Vec<_>>().join(" "));
    }
    if title == "Untitled thread" {
        parts.push(short_id(&thread.id).to_owned());
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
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
