use super::{TimelineItemKind, TimelineState};
use crate::app::Theme;
use crate::app::{NativeMessage, NativeToolCall};
use roder_api::media::video::is_video_path;
use std::{ops::Range, sync::Arc};

type Rows = Arc<[Arc<NativeMessage>]>;

// One snapshot per timeline. Scrolling and editing the composer share the
// entire slice. Paging and live deltas only format the changed ends, including
// the tool group touching each boundary. Old frames keep immutable rows.
#[derive(Debug)]
pub(super) struct Snapshot {
    theme: Theme,
    rows: Rows,
    // Source item index of each grouped, visible row before any pending prepend.
    starts: Vec<usize>,
    prepended: usize,
    // Cumulative visible prefix length survives coalescing several published
    // frames into one UI update. Source item counts include hidden rows.
    prepended_rows: usize,
    dirty_from: Option<usize>,
}

impl Snapshot {
    pub(super) fn invalidate_from(&mut self, index: usize) {
        self.dirty_from = Some(self.dirty_from.map_or(index, |old| old.min(index)));
    }

    pub(super) fn prepend(&mut self, count: usize) {
        self.prepended += count;
        self.dirty_from = self.dirty_from.map(|i| i + count);
    }

    fn reusable(&self) -> Range<usize> {
        let start = usize::from(
            self.prepended > 0
                && self
                    .rows
                    .first()
                    .is_some_and(|r| !r.tools.is_empty() || r.role == "Error"),
        );
        let end = self.dirty_from.map_or(self.rows.len(), |dirty| {
            self.starts
                .partition_point(|&i| i + self.prepended < dirty)
                .saturating_sub(1)
        });
        start..end
    }
}

impl TimelineState {
    pub(in crate::app) fn native_messages(&self, theme: Theme) -> Rows {
        self.native_frame(theme).0
    }

    pub(in crate::app) fn native_frame(&self, theme: Theme) -> (Rows, usize) {
        let mut cache = self.native_cache.lock().unwrap();
        let prior = cache.as_ref().filter(|s| s.theme == theme);
        if let Some(s) = prior
            && s.prepended == 0
            && s.dirty_from.is_none()
        {
            return (s.rows.clone(), s.prepended_rows);
        }
        let mut starts = Vec::new();
        let mut rows = Vec::new();
        let mut suffix = 0;
        if let Some(s) = prior
            && let keep = s.reusable()
            && !keep.is_empty()
        {
            let prefix = s.starts[keep.start] + s.prepended;
            if s.prepended > 0 {
                self.build_native_rows(theme, 0..prefix, &mut starts, &mut rows);
            }
            starts.extend(s.starts[keep.clone()].iter().map(|i| *i + s.prepended));
            rows.extend_from_slice(&s.rows[keep.clone()]);
            suffix = s
                .starts
                .get(keep.end)
                .map_or(self.items.len(), |i| *i + s.prepended);
        }
        self.build_native_rows(theme, suffix..self.items.len(), &mut starts, &mut rows);
        // Locate the original first visible item in the newly grouped source
        // ranges. A page can merge tools across the boundary while a live
        // append changes every previous message in the same frame.
        let prepended_rows = cache.as_ref().map_or(0, |s| {
            let Some(first) = s.starts.first().filter(|_| s.prepended > 0) else {
                return s.prepended_rows;
            };
            let boundary = first + s.prepended;
            s.prepended_rows + starts.partition_point(|&i| i <= boundary).saturating_sub(1)
        });
        let rows: Rows = rows.into();
        *cache = Some(Snapshot {
            theme,
            rows: rows.clone(),
            starts,
            dirty_from: None,
            prepended: 0,
            prepended_rows,
        });
        (rows, prepended_rows)
    }

    fn build_native_rows(
        &self,
        theme: Theme,
        range: Range<usize>,
        starts: &mut Vec<usize>,
        rows: &mut Vec<Arc<NativeMessage>>,
    ) {
        use TimelineItemKind::*;
        let mut group: Option<NativeMessage> = None;
        let mut viewing_images = false;
        for index in range {
            let item = &self.items[index];
            let (role, text, detail) = match &item.kind {
                User(t, ..) => ("You", t.clone(), None),
                Assistant(m) => ("Roder", m.text.clone(), None),
                // Flash displays these in its controls and status line.
                // Skip them before grouping tools and indexing messages.
                Reasoning(_) | TerminalNotice(_) => continue,
                Error(t) => {
                    if let Some(previous) = group.as_mut()
                        && previous.role == "Error"
                        && previous.text == *t
                    {
                        let count = previous
                            .detail
                            .as_deref()
                            .and_then(|n| n.parse::<usize>().ok())
                            .unwrap_or(1);
                        previous.detail = Some((count + 1).to_string());
                        continue;
                    }
                    ("Error", t.clone(), None)
                }
                Shell(t) => ("Shell", t.clone(), None),
                ShellOutput(t) => ("Output", t.clone(), None),
                System(t)
                    if t.starts_with("user input requested: ")
                        || t.starts_with("user input resolved: ") =>
                {
                    continue;
                }
                System(t) => ("System", t.clone(), None),
                Compaction { text, running } => (
                    if *running { "Compacting" } else { "Compaction" },
                    text.trim_end_matches('.').to_owned(),
                    None,
                ),
                Tool(_) => ("Tool", String::new(), None),
                // Some streaming providers omit usage. A completed answer
                // with no reported counts should only show its elapsed time.
                TurnCompleted(t) if t.input_tokens == 0 && t.output_tokens == 0 => (
                    "Turn",
                    format!("Completed in {:.1}s", t.elapsed.as_secs_f32()),
                    None,
                ),
                TurnCompleted(t) => (
                    "Turn",
                    format!(
                        "Completed in {:.1}s · {} input · {} output tokens",
                        t.elapsed.as_secs_f32(),
                        t.input_tokens,
                        t.output_tokens
                    ),
                    None,
                ),
                SubagentTrace(t) => ("Agent", t.summary.title.clone(), Some(t.items.join("\n"))),
                PlanReview(t) => (
                    "Plan",
                    format!("{} · {:?}", t.review.title, t.review.status),
                    Some(
                        t.review
                            .steps
                            .iter()
                            .map(|step| {
                                format!("{} {}", if step.completed { "✓" } else { "○" }, step.title)
                            })
                            .chain(std::iter::once(t.review.markdown.clone()))
                            .chain(t.review.comments.iter().map(|c| c.body.clone()))
                            .collect::<Vec<_>>()
                            .join("\n"),
                    ),
                ),
            };
            let mut images = match &item.kind {
                User(_, paths, _) => paths.clone(),
                Tool(t) if t.entry.name.starts_with("chrome_") => self.image_previews.paths(index),
                Tool(t) if matches!(t.status, super::ToolTimelineStatus::Completed) => {
                    super::tool_image_paths(
                        &self.image_origin,
                        &t.entry.name,
                        &t.entry.arguments,
                        t.output.as_deref(),
                    )
                }
                _ => self.image_previews.paths(index),
            };
            // The native window has no video player.
            images.retain(|path| !is_video_path(path));
            let mut message = NativeMessage {
                prompt: match &item.kind {
                    User(_, _, origin) => Some(origin.clone()),
                    _ => None,
                },
                completed_reply: match &item.kind {
                    Assistant(m) => m.completed_reply.clone(),
                    _ => None,
                },
                tools: match &item.kind {
                    Tool(t) => vec![t.native_call(theme, images.len())],
                    _ => Vec::new(),
                },
                color: match &item.kind {
                    Error(_) => theme.error,
                    Shell(_) | ShellOutput(_) => theme.shell,
                    Tool(t) if matches!(t.status, super::ToolTimelineStatus::Running) => {
                        theme.tool_running
                    }
                    Tool(_) => theme.tool,
                    TurnCompleted(_) | System(_) | Compaction { .. } => theme.muted,
                    _ => theme.text,
                },
                role,
                text,
                detail,
                images,
            };
            let viewed = !message.images.is_empty()
                && matches!(&item.kind, Tool(t) if matches!(t.entry.name.as_str(), "view_image" | "functions.view_image"));
            if !message.tools.is_empty()
                && let Some(previous) = group.as_mut()
                && !previous.tools.is_empty()
                && previous.tools[0].title != "Questions"
                && message.tools[0].title != "Questions"
                && previous.tools[0].is_chrome() == message.tools[0].is_chrome()
                && (message.tools[0].is_chrome()
                    || (viewed && viewing_images)
                    || (message.images.is_empty() && previous.images.is_empty()))
            {
                if viewed {
                    previous.images.append(&mut message.images);
                } else if !message.images.is_empty() {
                    previous.images = message.images;
                }
                previous.tools.append(&mut message.tools);
            } else {
                if let Some(complete) = group.replace(message) {
                    rows.push(Arc::new(complete));
                }
                starts.push(index);
            }
            viewing_images = viewed;
        }
        if let Some(complete) = group {
            rows.push(Arc::new(complete));
        }
    }
}

impl super::ToolTimelineTool {
    fn native_headline(&self, command: Option<&str>, image_count: usize) -> (String, String) {
        let (title, mut subject) = self.headline(command);
        let name = self
            .entry
            .name
            .rsplit(['.', '/'])
            .next()
            .unwrap_or(&self.entry.name);
        let title = match name {
            "request_user_input" => {
                subject.clear();
                "Questions".into()
            }
            "update_plan" | "task_ledger_update" => {
                subject.clear();
                "Update plan".into()
            }
            "media_generate_image" | "media_attach" | "view_image" => {
                subject.clear();
                let title = media_title(name, self.status, image_count);
                let video = serde_json::from_str::<serde_json::Value>(&self.entry.arguments)
                    .ok()
                    .and_then(|arguments| Some(is_video_path(arguments["path"].as_str()?.as_ref())))
                    .unwrap_or_default();
                if video {
                    title.replace("image", "video")
                } else {
                    title
                }
            }
            "read_file" => "Read".into(),
            "read_skill_file" | "read_skill" => "Read skill".into(),
            "search_files" | "glob" | "grep" => "Search".into(),
            _ => title,
        };
        (title, subject)
    }

    fn native_call(&self, theme: crate::app::Theme, image_count: usize) -> NativeToolCall {
        use super::ToolTimelineStatus::*;
        let shell = super::is_shell_like_tool(&self.entry.name);
        let command = shell.then(|| self.shell_command()).flatten();
        let mut diff = super::patch_preview::tool_diff_preview(&self.entry);
        let mut live_patch = None;
        // Remote operations can have the same basename as built-in tools.
        let (title, subject) = if let Some(integration) = integration_headline(&self.entry.name) {
            integration
        } else if self.status == Running
            && matches!(
                self.entry.name.as_str(),
                "apply_patch" | "functions.apply_patch"
            )
        {
            let (title, patch) = diff.take().map_or_else(
                || {
                    (
                        "Applying patch".into(),
                        crate::app::NativeLivePatch::default(),
                    )
                },
                |preview| preview.live_patch(),
            );
            live_patch = Some(patch);
            (title, String::new())
        } else if let Some(diff) = &diff {
            (diff.title(), String::new())
        } else {
            self.native_headline(command.as_deref(), image_count)
        };
        let color = match self.status {
            Failed => theme.error,
            Running => theme.tool_running,
            Completed
                if matches!(
                    title.as_str(),
                    "Read" | "Read skill" | "Search" | "List files"
                ) =>
            {
                theme.diff_added
            }
            Completed => theme.mode_plan,
        };
        let input = command.map(|c| format!("$ {c}")).unwrap_or_else(|| {
            let args = self.entry.arguments.trim();
            if args == "{}" {
                String::new()
            } else {
                args.into()
            }
        });
        NativeToolCall {
            name: self.entry.name.clone(),
            changes: diff
                .as_ref()
                .map(|d| d.native_changes())
                .unwrap_or_default(),
            live_patch,
            id: self.tool_id.clone(),
            title,
            subject,
            status: self.status,
            color,
            shell,
            diff: diff.map_or_else(Vec::new, |d| d.native_lines(theme)),
            input,
            output: self.output.clone().unwrap_or_default(),
        }
    }
}

const INTEGRATION_SUFFIX: &str = " integration";

impl NativeToolCall {
    pub fn is_chrome(&self) -> bool {
        self.integration_name() == Some("Chrome")
    }

    /// Provider label for grouping related native tool activity.
    pub fn integration_name(&self) -> Option<&str> {
        self.title.strip_suffix(INTEGRATION_SUFFIX)
    }
}

// Split the MCP namespace before formatting the title. The subject identifies
// the operation, while its arguments stay in the expandable input section.
fn integration_headline(name: &str) -> Option<(String, String)> {
    if let Some(action) = name.strip_prefix("chrome_") {
        let label = match action {
            "captions" => "Reading video captions",
            "upload" => "Attaching a file",
            "download" => "Starting a download",
            "bookmark" => "Bookmarking the page",
            "bookmarks_search" => "Searching bookmarks",
            "history_search" => "Searching browser history",
            "tabs_list" => "Checking open tabs",
            "tab_open" => "Opening a tab",
            "tab_close" => "Closing a tab",
            "tab_activate" => "Switching tabs",
            "tabs_group" => "Organizing tabs",
            "navigate" => "Navigating to a page",
            "reload" => "Reloading the tab",
            "dom_snapshot" => "Reading page structure",
            "wait_for" => "Waiting for a page change",
            "page_snapshot" => "Inspecting the page",
            "page_text" => "Reading page text",
            "screenshot" => "Capturing the visible tab",
            "click" => "Clicking an element",
            "type" => "Entering text",
            "keypress" => "Pressing a key",
            "select" => "Choosing an option",
            "scroll" => "Scrolling the page",
            "highlight" => "Highlighting an element",
            "console_read" => "Reading the console",
            "network_read" => "Checking network activity",
            _ => {
                return Some((
                    "Chrome integration".into(),
                    super::preview::tool_title(action),
                ));
            }
        };
        return Some(("Chrome integration".into(), label.into()));
    }
    let (server, tool) = name.strip_prefix("mcp__")?.split_once("__")?;
    if server.is_empty() {
        return None;
    }
    let (server, tool) = match (server, tool.strip_prefix("github_")) {
        ("codex_apps", Some(action)) => ("github", action),
        _ => (server, tool),
    };
    let provider = match server.to_ascii_lowercase().as_str() {
        "github" => "GitHub".into(),
        "gitlab" => "GitLab".into(),
        _ => super::preview::tool_title(server),
    };
    let action = tool.replace(['_', '-', '.', '/'], " ");
    let mut chars = action.chars();
    let subject = format!("{}{}", chars.next()?.to_uppercase(), chars.as_str());
    Some((format!("{provider}{INTEGRATION_SUFFIX}"), subject))
}

fn media_title(name: &str, status: super::ToolTimelineStatus, count: usize) -> String {
    use super::ToolTimelineStatus::*;
    let (action, running, completed) = match name {
        "view_image" => ("View", "Viewing", "Viewed"),
        "media_attach" => ("Attach", "Attaching", "Attached"),
        _ => ("Generate", "Generating", "Generated"),
    };
    let noun = if name == "media_attach" && count == 0 {
        "media"
    } else {
        "image"
    };
    match status {
        Running => format!("{running} {noun}…"),
        Failed => format!("{action} {noun}"),
        Completed if count > 1 => format!("{completed} {count} images"),
        Completed => format!("{completed} {noun}"),
    }
}

impl TimelineState {
    pub(in crate::app) fn attach_chrome_preview(
        &mut self,
        tool_id: &str,
        payload: Option<&serde_json::Value>,
    ) {
        let Some(index) = self.tool_indices.get(tool_id).copied() else {
            return;
        };
        let TimelineItemKind::Tool(tool) = &self.items[index].kind else {
            return;
        };
        if !tool.entry.name.starts_with("chrome_") {
            return;
        }
        let Some(payload) = payload else { return };
        let url = payload["chromePreview"]
            .as_str()
            .filter(|s| s.len() <= 256 * 1024 && s.starts_with("data:image/jpeg;base64,"))
            .or_else(|| {
                (tool.entry.name == "chrome_screenshot")
                    .then(|| payload["__view_image"]["image_url"].as_str())
                    .flatten()
                    .filter(|s| {
                        s.len() <= 12 * 1024 * 1024 && s.starts_with("data:image/png;base64,")
                    })
            });
        if let Some(path) = url.and_then(|url| self.stored_images.materialize(url)) {
            self.image_previews.attach(index, [path]);
            self.invalidate_render_cache();
            self.mutate_item(index);
        }
    }
}
