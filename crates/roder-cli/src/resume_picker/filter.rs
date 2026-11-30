use std::fs;
use std::path::{Path, PathBuf};

use roder_protocol::{Item, Thread};
use time::UtcOffset;

pub(super) fn filtered_threads(
    threads: &[Thread],
    query: &str,
    only_current_directory: bool,
    current_dir: Option<&str>,
) -> Vec<usize> {
    let current_path = current_dir.map(|dir| normalize_path_for_filter(Path::new(dir)));
    let query = query.trim().to_ascii_lowercase();
    let mut matches: Vec<_> = threads
        .iter()
        .enumerate()
        .filter_map(|(index, thread)| {
            if only_current_directory
                && !thread_in_current_directory(Some(thread.cwd.as_str()), current_path.as_deref())
            {
                return None;
            }
            if query.is_empty() || searchable_text(thread).contains(&query) {
                Some(index)
            } else {
                None
            }
        })
        .collect();

    matches.sort_by(|left, right| threads[*right].updated_at.cmp(&threads[*left].updated_at));
    matches
}

fn thread_in_current_directory(thread_workspace: Option<&str>, current_dir: Option<&Path>) -> bool {
    let Some(current_dir) = current_dir else {
        return false;
    };
    let Some(thread_workspace) = thread_workspace else {
        return false;
    };
    let normalized_thread_workspace = normalize_path_for_filter(Path::new(thread_workspace));
    normalized_thread_workspace.starts_with(current_dir)
}

fn normalize_path_for_filter(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn searchable_text(thread: &Thread) -> String {
    [
        thread_title(thread),
        thread.cwd.clone(),
        thread.model_provider.clone(),
        thread.model.clone(),
        thread.id.clone(),
    ]
    .join(" ")
    .to_ascii_lowercase()
}

pub(super) fn thread_title(thread: &Thread) -> String {
    thread
        .name
        .clone()
        .filter(|title| !title.trim().is_empty())
        .or_else(|| (!thread.preview.trim().is_empty()).then(|| thread.preview.clone()))
        .unwrap_or_else(|| format!("Thread {}", short_id(&thread.id)))
}

pub(super) fn thread_line(thread: &Thread, width: usize) -> String {
    let workspace = compacted_workspace(Some(thread.cwd.as_str()));
    let model = thread_model_label(thread);
    let date = human_time(thread.updated_at);
    let message_count = thread_message_count(thread);
    let title = thread_title(thread);
    let short_id = short_id(&thread.id);

    let reserved = 20 + 3; // date + separators.
    let free = width.saturating_sub(reserved.max(1));
    let title_width = (free.saturating_mul(40) / 100).max(12);
    let workspace_width = (free.saturating_mul(28) / 100).max(10);
    let model_width = (free.saturating_mul(18) / 100).max(8);
    let right = format!(
        "{} msg{} [{}]",
        message_count,
        if message_count == 1 { "" } else { "s" },
        short_id
    );
    let right_width = free.saturating_sub(title_width + workspace_width + model_width);

    let title = truncate(&title, title_width);
    let workspace = truncate(&workspace, workspace_width);
    let model = truncate(&model, model_width);
    let right = truncate(&right, right_width.max(1));

    let line = format!(
        "{}  {}  |  {}  |  {}  |  {}",
        date, title, workspace, model, right,
    );
    fit_line(&line, width)
}

fn thread_model_label(thread: &Thread) -> String {
    if thread.model.trim().is_empty() {
        thread.model_provider.clone()
    } else if thread.model_provider.trim().is_empty() {
        thread.model.clone()
    } else {
        format!("{}/{}", thread.model_provider, thread.model)
    }
}

fn thread_message_count(thread: &Thread) -> usize {
    if let Some(message_count) = thread.message_count {
        return message_count as usize;
    }
    thread
        .turns
        .as_deref()
        .unwrap_or_default()
        .iter()
        .flat_map(|turn| turn.items.iter())
        .filter(|item| matches!(item, Item::UserMessage { .. } | Item::AgentMessage { .. }))
        .count()
}

fn human_time(ts: i64) -> String {
    let ts =
        time::OffsetDateTime::from_unix_timestamp(ts).unwrap_or(time::OffsetDateTime::UNIX_EPOCH);
    let local_ts = UtcOffset::current_local_offset()
        .ok()
        .map(|offset| ts.to_offset(offset))
        .unwrap_or(ts);
    local_ts
        .format(
            &time::format_description::parse_borrowed::<2>("[year]-[month]-[day] [hour]:[minute]")
                .unwrap(),
        )
        .unwrap_or_else(|_| local_ts.unix_timestamp().to_string())
}

fn compacted_workspace(workspace: Option<&str>) -> String {
    let workspace = workspace
        .filter(|workspace| !workspace.trim().is_empty())
        .unwrap_or("(unknown directory)");

    let Ok(home) = std::env::var("HOME") else {
        return workspace.to_string();
    };
    let Ok(workspace_path) = Path::new(workspace).canonicalize() else {
        return workspace.to_string();
    };

    if workspace_path.starts_with(&home) {
        workspace_path
            .strip_prefix(home)
            .map(|relative| format!("~{}", relative.display()))
            .unwrap_or_else(|_| workspace.to_string())
    } else {
        workspace.to_string()
    }
}

pub(super) fn short_id(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

fn truncate(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        return value.to_string();
    }
    if max <= 3 {
        return value.chars().take(max).collect();
    }
    let mut out = value.chars().take(max - 3).collect::<String>();
    out.push_str("...");
    out
}

pub(super) fn fit_line(value: &str, width: usize) -> String {
    truncate(value, width)
}

#[cfg(test)]
mod tests {
    use roder_protocol::{Item, ThreadStatus, Turn};
    use time::{Duration, OffsetDateTime};

    use super::*;
    use crate::resume_picker::{
        FOOTER_ROWS, HEADER_ROWS, MAX_VISIBLE_THREADS, picker_height, reserved_start_row,
        rows_available_from,
    };

    #[test]
    fn filters_threads_by_title_workspace_and_id() {
        let threads = vec![
            thread(
                "thread-alpha",
                Some("Fix resume menu"),
                Some("/Users/pz/w/roder"),
            ),
            thread("thread-beta", Some("Other work"), Some("/tmp/example")),
        ];

        let no_query = filtered_threads(&threads, "", false, None);
        assert_eq!(no_query.len(), 2);
        assert_eq!(filtered_threads(&threads, "roder", false, None), vec![0]);
        assert_eq!(filtered_threads(&threads, "beta", false, None), vec![1]);
        assert_eq!(filtered_threads(&threads, "resume", false, None), vec![0]);
    }

    #[test]
    fn filters_only_current_directory() {
        let threads = vec![
            thread(
                "thread-alpha",
                Some("Fix resume menu"),
                Some("/Users/pz/w/roder"),
            ),
            thread("thread-beta", Some("Other work"), Some("/tmp/example")),
        ];

        let current = Some("/Users/pz/w/roder");
        let all = filtered_threads(&threads, "", false, current);
        let local = filtered_threads(&threads, "", true, current);

        assert_eq!(all.len(), 2);
        assert_eq!(local, vec![0]);
    }

    #[test]
    fn thread_line_includes_directory_model_count_and_short_id() {
        let thread = thread(
            "123456789abcdef",
            Some("Fix resume menu"),
            Some("/Users/pz/w/roder"),
        );

        let detail = thread_line(&thread, 220);

        assert!(detail.contains("roder"));
        assert!(detail.contains("mock"));
        assert!(detail.contains("2 msg"));
        assert!(detail.contains("12345678"));
    }

    #[test]
    fn picker_height_caps_to_visible_rows_plus_chrome() {
        assert_eq!(picker_height(0), HEADER_ROWS + 1 + FOOTER_ROWS);
        assert_eq!(picker_height(3), HEADER_ROWS + 3 + FOOTER_ROWS);
        assert_eq!(
            picker_height(MAX_VISIBLE_THREADS + 20),
            HEADER_ROWS + MAX_VISIBLE_THREADS as u16 + FOOTER_ROWS
        );
    }

    #[test]
    fn reserved_start_row_moves_origin_above_reserved_space() {
        assert_eq!(rows_available_from(20, 24), 4);
        assert_eq!(reserved_start_row(23, 15), 9);
    }

    #[test]
    fn fit_line_stays_within_terminal_width() {
        let line = fit_line("abcdefghijklmnopqrstuvwxyz", 10);

        assert_eq!(line.chars().count(), 10);
        assert_eq!(line, "abcdefg...");
    }

    fn thread(id: &str, title: Option<&str>, workspace: Option<&str>) -> Thread {
        thread_with_updated_at(
            id,
            title,
            workspace,
            OffsetDateTime::UNIX_EPOCH + Duration::seconds(1),
        )
    }

    #[test]
    fn sorts_filtered_threads_by_updated_at_desc() {
        let older = thread_with_updated_at(
            "thread-old",
            Some("Older thread"),
            Some(std::env::temp_dir().to_string_lossy().as_ref()),
            OffsetDateTime::UNIX_EPOCH + Duration::seconds(1),
        );
        let newer = thread_with_updated_at(
            "thread-new",
            Some("Newer thread"),
            Some(std::env::temp_dir().to_string_lossy().as_ref()),
            OffsetDateTime::UNIX_EPOCH + Duration::seconds(10),
        );
        let threads = vec![older, newer];

        let results = filtered_threads(&threads, "", false, None);
        assert_eq!(results, vec![1, 0]);
    }

    fn thread_with_updated_at(
        id: &str,
        title: Option<&str>,
        workspace: Option<&str>,
        updated_at: OffsetDateTime,
    ) -> Thread {
        Thread {
            id: id.to_string(),
            preview: title.unwrap_or("Untitled thread").to_string(),
            tool_allowlist: Vec::new(),
            service_tier: None,
            developer_instructions: None,
            external_tools: Vec::new(),
            runner: None,
            parent_thread_id: None,
            workspace_fork: None,
            model_provider: "mock".to_string(),
            model: "mock".to_string(),
            selection_mode: None,
            created_at: OffsetDateTime::UNIX_EPOCH.unix_timestamp(),
            updated_at: updated_at.unix_timestamp(),
            status: ThreadStatus {
                kind: "idle".to_string(),
                active_turn_id: None,
                active_flags: Vec::new(),
            },
            cwd: workspace.unwrap_or("/tmp").to_string(),
            workspace_id: None,
            root_id: None,
            name: title.map(str::to_string),
            message_count: None,
            turns: Some(vec![Turn {
                id: "turn-a".to_string(),
                items: vec![user_message("hi"), agent_message("hello")],
                items_view: "default".to_string(),
                status: "completed".to_string(),
                error: None,
                started_at: None,
                completed_at: None,
                duration_ms: None,
                usage: None,
                finish_reason: None,
            }]),
            usage: None,
        }
    }

    fn user_message(text: &str) -> Item {
        Item::UserMessage {
            id: "userMessage-id".to_string(),
            text: text.to_string(),
            images: Vec::new(),
            status: None,
        }
    }

    fn agent_message(text: &str) -> Item {
        Item::AgentMessage {
            id: "agentMessage-id".to_string(),
            text: text.to_string(),
            phase: None,
            status: None,
        }
    }
}
