//! Discover and read Pi-owned session files without starting a Pi process.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::{Context, ensure};
use roder_api::backend::{
    BackendHistoryItem, BackendHistoryTurn, BackendThreadSnapshot, BackendThreadSummary,
};
use serde_json::Value;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::events::{content_text, tokens, user_message};

const MAX_HEADER_BYTES: u64 = 1024 * 1024;
const MAX_RECORD_BYTES: usize = 32 * 1024 * 1024;

pub(crate) struct SavedSession {
    pub(crate) path: PathBuf,
    pub(crate) summary: BackendThreadSummary,
}

pub(crate) async fn list(
    cwd: &Path,
    limit: Option<usize>,
) -> anyhow::Result<Vec<BackendThreadSummary>> {
    let paths = SessionPaths::for_cwd(cwd);
    Ok(tokio::task::spawn_blocking(move || {
        let mut seen = HashSet::new();
        let files = candidates(&paths);
        let discovered = discovered_paths(&files);
        files
            .iter()
            .filter_map(|(path, updated)| {
                read_session(path, *updated, None, &discovered)
                    .ok()
                    .flatten()
            })
            .filter(|entry| seen.insert(entry.summary.id.clone()))
            .take(limit.unwrap_or(usize::MAX))
            .map(|mut entry| {
                entry.summary.snapshot.turns.clear();
                entry.summary
            })
            .collect()
    })
    .await?)
}

pub(crate) async fn find(cwd: &Path, id: &str) -> anyhow::Result<SavedSession> {
    let paths = SessionPaths::for_cwd(cwd);
    let id = id.to_owned();
    tokio::task::spawn_blocking(move || {
        let files = candidates(&paths);
        let discovered = discovered_paths(&files);
        for (path, updated) in &files {
            if let Some(saved) = read_session(path, *updated, Some(&id), &discovered)? {
                return Ok(saved);
            }
        }
        anyhow::bail!("Pi session {id:?} was not found")
    })
    .await?
}

/// Read the file that Pi itself returned for a new branch. Unlike discovery
/// from a cwd, this also works when the source used a custom session directory.
pub(crate) async fn read_created_branch(path: PathBuf, id: String) -> anyhow::Result<SavedSession> {
    tokio::task::spawn_blocking(move || {
        let modified = path
            .metadata()?
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)?;
        let updated = i64::try_from(modified.as_secs()).unwrap_or(i64::MAX);
        read_session(&path, updated, Some(&id), &HashSet::new())?
            .context("Pi branch file has no matching session")
    })
    .await?
}

struct SessionPaths {
    global: Option<PathBuf>,
    custom: Option<PathBuf>,
}

impl SessionPaths {
    fn for_cwd(cwd: &Path) -> Self {
        let agent = env_path("PI_CODING_AGENT_DIR")
            .or_else(|| dirs::home_dir().map(|home| home.join(".pi/agent")));
        let agent = agent.map(|path| resolve(cwd, &path));
        let custom = env_path("PI_CODING_AGENT_SESSION_DIR")
            .or_else(|| session_setting(&cwd.join(".pi/settings.json")))
            .or_else(|| {
                agent
                    .as_ref()
                    .and_then(|dir| session_setting(&dir.join("settings.json")))
            })
            .map(|path| resolve(cwd, &path));
        Self {
            global: agent.map(|dir| dir.join("sessions")),
            custom,
        }
    }
}

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn session_setting(path: &Path) -> Option<PathBuf> {
    let data: Value = serde_json::from_reader(BufReader::new(File::open(path).ok()?)).ok()?;
    data["sessionDir"]
        .as_str()
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

fn resolve(cwd: &Path, path: &Path) -> PathBuf {
    if let Ok(suffix) = path.strip_prefix("~")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(suffix);
    }
    cwd.join(path)
}

fn candidates(paths: &SessionPaths) -> Vec<(PathBuf, i64)> {
    fn append(dir: &Path, files: &mut Vec<(PathBuf, i64)>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "jsonl")
                && let Ok(meta) = path.metadata()
                && meta.is_file()
            {
                let updated = meta
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |elapsed| elapsed.as_secs() as i64);
                files.push((path, updated));
            }
        }
    }
    let mut files = Vec::new();
    if let Some(root) = &paths.global
        && let Ok(entries) = fs::read_dir(root)
    {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                append(&entry.path(), &mut files);
            }
        }
    }
    if let Some(dir) = &paths.custom {
        append(dir, &mut files);
    }
    files.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    files.dedup_by(|a, b| a.0 == b.0);
    files
}

fn discovered_paths(files: &[(PathBuf, i64)]) -> HashSet<PathBuf> {
    // Pi may record a canonical directory (on macOS /private/var) while
    // discovery started from its /var alias. Index both spellings using
    // only directories we discovered ourselves.
    let mut paths = HashSet::new();
    for (path, _) in files {
        paths.insert(path.clone());
        if let Some(parent) = path.parent()
            && let Ok(real) = parent.canonicalize()
            && let Some(name) = path.file_name()
        {
            paths.insert(real.join(name));
        }
    }
    paths
}

fn read_header(reader: &mut impl BufRead) -> std::io::Result<Option<Value>> {
    let mut line = Vec::new();
    reader.take(MAX_HEADER_BYTES).read_until(b'\n', &mut line)?;
    Ok(serde_json::from_slice(&line).ok())
}

fn parent_session_id(header: &Value, discovered: &HashSet<PathBuf>) -> Option<String> {
    // The parent reference comes from a file. Read only headers of sessions
    // discovered independently; never follow a path supplied by the reference.
    let parent = discovered.get(Path::new(header["parentSession"].as_str()?))?;
    let metadata = read_header(&mut BufReader::new(File::open(parent).ok()?)).ok()??;
    (metadata["type"] == "session" && metadata["cwd"].is_string())
        .then(|| metadata["id"].as_str())
        .flatten()
        .filter(|id| !id.is_empty() && header["id"].as_str() != Some(*id))
        .map(str::to_owned)
}

fn read_session(
    path: &Path,
    updated: i64,
    wanted: Option<&str>,
    discovered: &HashSet<PathBuf>,
) -> anyhow::Result<Option<SavedSession>> {
    let Ok(file) = File::open(path) else {
        return Ok(None);
    };
    let mut reader = BufReader::new(file);
    let Some(header) = read_header(&mut reader)? else {
        return Ok(None);
    };
    let (Some(id), Some(cwd)) = (header["id"].as_str(), header["cwd"].as_str()) else {
        return Ok(None);
    };
    if header["type"] != "session" || wanted.is_some_and(|wanted| wanted != id) {
        return Ok(None);
    }
    let created_at = timestamp(&header).unwrap_or(updated);
    let parent_thread_id = parent_session_id(&header, discovered);
    let mut entries = Vec::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        if (&mut reader)
            .take(MAX_RECORD_BYTES as u64 + 1)
            .read_until(b'\n', &mut line)?
            == 0
        {
            break;
        }
        ensure!(
            line.len() <= MAX_RECORD_BYTES,
            "Pi session has an oversized record: {}",
            path.display()
        );
        if let Ok(entry) = serde_json::from_slice::<Value>(&line) {
            entries.push(entry);
        }
    }
    let mut model = String::new();
    let mut reasoning = None;
    let mut turns = Vec::new();
    for (entry_id, entry) in active_branch(&entries, header["version"].as_u64()) {
        let message = &entry["message"];
        match entry["type"].as_str() {
            Some("model_change") => {
                if let (Some(provider), Some(id)) =
                    (entry["provider"].as_str(), entry["modelId"].as_str())
                {
                    model = format!("{provider}/{id}");
                }
            }
            Some("thinking_level_change") => {
                reasoning = entry["thinkingLevel"].as_str().map(str::to_owned);
            }
            Some("message") if message["role"] == "user" => {
                let message = user_message(&message["content"]);
                turns.push(BackendHistoryTurn {
                    id: entry_id.clone(),
                    status: "interrupted".into(),
                    started_at: timestamp(entry),
                    completed_at: None,
                    usage: None,
                    items: vec![BackendHistoryItem::User {
                        id: entry_id,
                        text: message.text,
                        images: message.images,
                    }],
                });
            }
            Some("message") => {
                if model.is_empty()
                    && let (Some(provider), Some(id)) =
                        (message["provider"].as_str(), message["model"].as_str())
                {
                    model = format!("{provider}/{id}");
                }
                if let Some(turn) = turns.last_mut() {
                    add_message(turn, entry_id, entry);
                }
            }
            Some("compaction") => {
                if let Some(turn) = turns.last_mut()
                    && let Some(summary) = entry["summary"].as_str()
                {
                    turn.items.push(BackendHistoryItem::Compaction {
                        id: entry_id,
                        summary: summary.into(),
                    });
                    if let Some(usage) = tokens(&entry["usage"]) {
                        match &mut turn.usage {
                            Some(total) => {
                                // Summarizer input is billed usage, not the retained context size.
                                let context = total.context_tokens;
                                total.add_assign(&usage);
                                total.context_tokens = context;
                            }
                            None => turn.usage = Some(usage.with_context_tokens(None)),
                        }
                    }
                }
            }
            Some("branch_summary") => {
                if let Some(turn) = turns.last_mut()
                    && let Some(summary) = entry["summary"].as_str()
                {
                    turn.items.push(BackendHistoryItem::Other {
                        id: entry_id,
                        payload: serde_json::json!({"type":entry["type"],"summary":summary}),
                    });
                }
            }
            _ => {}
        }
    }
    // Pi session names apply to the entire session, not just its current branch.
    let name = entries
        .iter()
        .rev()
        .find(|entry| entry["type"] == "session_info")
        .and_then(|entry| session_name(&entry["name"]));
    let preview = turns
        .iter()
        .flat_map(|turn| &turn.items)
        .find_map(|item| match item {
            BackendHistoryItem::User { text, .. } if !text.trim().is_empty() => Some(text.as_str()),
            _ => None,
        })
        .unwrap_or_default()
        .chars()
        .take(80)
        .collect();
    Ok(Some(SavedSession {
        path: path.canonicalize().context("resolving Pi session path")?,
        summary: BackendThreadSummary {
            id: id.into(),
            model,
            snapshot: BackendThreadSnapshot {
                preview,
                name,
                parent_thread_id,
                reasoning,
                cwd: cwd.into(),
                created_at,
                updated_at: updated.max(created_at),
                turns,
            },
        },
    }))
}

pub(crate) fn session_name(name: &Value) -> Option<String> {
    name.as_str()
        .filter(|name| !name.trim().is_empty())
        .map(str::to_owned)
}

fn active_branch(entries: &[Value], version: Option<u64>) -> Vec<(String, &Value)> {
    if version.unwrap_or(1) == 1 {
        return entries
            .iter()
            .enumerate()
            .map(|(index, entry)| (format!("entry-{index}"), entry))
            .collect();
    }
    let mut by_id: HashMap<_, _> = entries
        .iter()
        .filter_map(|entry| Some((entry["id"].as_str()?, entry)))
        .collect();
    let mut leaf = entries.iter().rev().find_map(|entry| entry["id"].as_str());
    let mut branch = Vec::new();
    while let Some(id) = leaf
        && let Some(entry) = by_id.remove(id)
    {
        branch.push((id.into(), entry));
        leaf = entry["parentId"].as_str();
    }
    branch.reverse();
    branch
}

fn timestamp(entry: &Value) -> Option<i64> {
    OffsetDateTime::parse(entry["timestamp"].as_str()?, &Rfc3339)
        .ok()
        .map(OffsetDateTime::unix_timestamp)
}

fn add_message(turn: &mut BackendHistoryTurn, id: String, entry: &Value) {
    let message = &entry["message"];
    match message["role"].as_str() {
        Some("assistant") => {
            turn.status = match message["stopReason"].as_str() {
                Some("error") => "failed",
                Some("aborted" | "toolUse" | "pending") => "interrupted",
                _ => "completed",
            }
            .into();
            turn.completed_at = timestamp(entry);
            if let Some(usage) = tokens(&message["usage"]) {
                match &mut turn.usage {
                    Some(total) => total.add_assign(&usage),
                    None => turn.usage = Some(usage),
                }
            }
            for (index, block) in message["content"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
            {
                match block["type"].as_str() {
                    Some("text") => {
                        if let Some(text) = block["text"].as_str().filter(|text| !text.is_empty()) {
                            turn.items.push(BackendHistoryItem::Agent {
                                id: format!("{id}-{index}"),
                                text: text.into(),
                            });
                        }
                    }
                    Some("thinking") if block["redacted"] != true => {
                        if let Some(text) =
                            block["thinking"].as_str().filter(|text| !text.is_empty())
                        {
                            turn.items.push(BackendHistoryItem::Reasoning {
                                id: format!("{id}-{index}"),
                                text: text.into(),
                            });
                        }
                    }
                    Some("toolCall") => {
                        if let (Some(tool_id), Some(name)) =
                            (block["id"].as_str(), block["name"].as_str())
                        {
                            turn.items.push(BackendHistoryItem::Tool {
                                id: tool_id.into(),
                                name: name.into(),
                                input: block.get("arguments").cloned(),
                                output: None,
                                status: "interrupted".into(),
                            });
                        }
                    }
                    _ => {}
                }
            }
        }
        Some("toolResult") => {
            if let Some(call) = message["toolCallId"].as_str() {
                let text = content_text(&message["content"]);
                let result_status = if message["isError"] == true {
                    "failed"
                } else {
                    "completed"
                };
                if let Some(BackendHistoryItem::Tool { output, status, .. }) =
                    turn.items.iter_mut().rev().find(
                        |item| matches!(item, BackendHistoryItem::Tool { id, .. } if id == call),
                    )
                {
                    *output = Some(text);
                    *status = result_status.into();
                } else {
                    turn.items.push(BackendHistoryItem::Tool {
                        id: call.into(),
                        name: message["toolName"].as_str().unwrap_or("Pi tool").into(),
                        input: None,
                        output: Some(text),
                        status: result_status.into(),
                    });
                }
            }
        }
        _ => {}
    }
}
