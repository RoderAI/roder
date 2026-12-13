use super::{TimelineItemKind, TimelineState};
use crate::app::{NativeMessage, NativeToolCall};
impl TimelineState {
    pub(in crate::app) fn native_messages(&self, theme: crate::app::Theme) -> Vec<NativeMessage> {
        use TimelineItemKind::*;
        self.items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                let (role, text, detail) = match &item.kind {
                    User(t, _) => ("You", t.clone(), None),
                    Assistant(m) => ("Roder", m.text.clone(), None),
                    Reasoning(_) if theme.hide_thinking => return None,
                    Reasoning(m) => ("Reasoning", m.text.clone(), None),
                    Error(t) => ("Error", t.clone(), None),
                    Shell(t) => ("Shell", t.clone(), None),
                    ShellOutput(t) => ("Output", t.clone(), None),
                    ResumeNotice(_) => return None,
                    System(t) => ("System", t.clone(), None),
                    Tool(_) => ("Tool", String::new(), None),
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
                    SubagentTrace(t) => {
                        ("Agent", t.summary.title.clone(), Some(t.items.join("\n")))
                    }
                    PlanReview(t) => (
                        "Plan",
                        format!("{} · {:?}", t.review.title, t.review.status),
                        Some(
                            t.review
                                .steps
                                .iter()
                                .map(|step| {
                                    format!(
                                        "{} {}",
                                        if step.completed { "✓" } else { "○" },
                                        step.title
                                    )
                                })
                                .chain(std::iter::once(t.review.markdown.clone()))
                                .chain(t.review.comments.iter().map(|c| c.body.clone()))
                                .collect::<Vec<_>>()
                                .join("\n"),
                        ),
                    ),
                };
                let images = match &item.kind {
                    User(_, paths) => paths.clone(),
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
                Some(NativeMessage {
                    tools: match &item.kind {
                        Tool(t) => vec![t.native_call(theme, images.len())],
                        _ => Vec::new(),
                    },
                    color: match &item.kind {
                        Error(_) => theme.error,
                        Shell(_) | ShellOutput(_) => theme.shell,
                        Reasoning(_) => theme.thinking,
                        Tool(t) if matches!(t.status, super::ToolTimelineStatus::Running) => {
                            theme.tool_running
                        }
                        Tool(_) => theme.tool,
                        TurnCompleted(_) | System(_) => theme.muted,
                        _ => theme.text,
                    },
                    role,
                    text,
                    detail,
                    images,
                })
            })
            .fold(Vec::<NativeMessage>::new(), |mut rows, mut message| {
                if !message.tools.is_empty()
                    && message.images.is_empty()
                    && let Some(previous) = rows.last_mut()
                    && !previous.tools.is_empty()
                    && previous.images.is_empty()
                {
                    previous.tools.append(&mut message.tools);
                } else {
                    rows.push(message);
                }
                rows
            })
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
            "media_generate_image" | "media_attach" | "view_image" => {
                subject.clear();
                media_title(name, self.status, image_count)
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
        let diff = super::patch_preview::tool_diff_preview(&self.entry);
        // Remote operations can have the same basename as built-in tools.
        let (title, subject) = if let Some(integration) = integration_headline(&self.entry.name) {
            integration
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
    /// Provider label for grouping related native tool activity.
    pub fn integration_name(&self) -> Option<&str> {
        self.title.strip_suffix(INTEGRATION_SUFFIX)
    }
}

// Split the MCP namespace before formatting the title. The subject identifies
// the operation, while its arguments stay in the expandable input section.
fn integration_headline(name: &str) -> Option<(String, String)> {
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
