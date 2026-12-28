use super::*;

impl TimelineState {
    #[cfg(test)]
    pub(super) fn set_tool_expanded(&mut self, tool_id: &str, expanded: bool) {
        self.fold_state.set_expanded(tool_id, expanded);
        if let Some(index) = self.tool_indices.get(tool_id).copied() {
            self.mutate_item(index);
        }
    }

    pub fn record_tool_requested(&mut self, tool_id: String, entry: ToolTimelineEntry) {
        self.flush_streaming_animation();
        if let Some(index) = self.tool_indices.get(&tool_id).copied() {
            if let Some(TimelineItem {
                kind: TimelineItemKind::Tool(tool),
            }) = self.items.get_mut(index)
            {
                // ToolCallRequested follows the inference arguments with a
                // display-only payload (e.g. path without write_file content).
                // Never replace a usable live diff with that summary.
                if !entry.arguments.trim().is_empty()
                    && (patch_preview::tool_diff_preview(&entry).is_some()
                        || patch_preview::tool_diff_preview(&tool.entry).is_none())
                {
                    tool.entry.arguments = entry.arguments;
                }
                if !entry.name.trim().is_empty() {
                    tool.entry.name = entry.name;
                }
                self.mutate_item(index);
            }
            return;
        }
        let index = self.items.len();
        if is_shell_like_tool(&entry.name) {
            self.collapse_previous_shell_tools();
        }
        self.items.push(TimelineItem {
            kind: TimelineItemKind::Tool(ToolTimelineTool {
                tool_id: tool_id.clone(),
                entry,
                status: ToolTimelineStatus::Running,
                output: None,
                started_at: local_now(),
                finished_at: None,
                swarm_progress: None,
            }),
        });
        self.invalidate_after_append();
        self.tool_indices.insert(tool_id, index);
        self.follow_live_updates_from_composer();
    }

    pub fn remove_tool(&mut self, tool_id: &str) -> bool {
        let Some(index) = self.tool_indices.remove(tool_id) else {
            return false;
        };
        self.items.remove(index);
        self.streaming_item = self
            .streaming_item
            .map(|stream| stream - usize::from(stream > index));
        self.stream_effects.item_removed(index);
        self.image_previews.remove(index);
        self.invalidate_render_cache();
        shift_indices_after_removal(&mut self.tool_indices, index);
        shift_indices_after_removal(&mut self.subagent_trace_indices, index);
        shift_indices_after_removal(&mut self.plan_review_indices, index);
        self.selected = match self.selected {
            Some(TOOL_OVERFLOW_INDEX) => self.selected,
            Some(selected) if selected > usize::MAX / 2 => {
                let anchor = work_row(selected);
                (anchor != index).then(|| work_row(anchor - usize::from(anchor > index)))
            }
            Some(selected) if selected == index => None,
            Some(selected) if selected > index => Some(selected - 1),
            selected => selected,
        };
        self.hit_rows.clear();
        self.follow_live_updates_from_composer();
        true
    }

    #[allow(dead_code)]
    pub fn record_tool_output_delta(&mut self, tool_id: &str, output_delta: &str) {
        if output_delta.is_empty() {
            return;
        }
        let Some(index) = self.tool_indices.get(tool_id).copied() else {
            return;
        };
        if let Some(TimelineItem {
            kind: TimelineItemKind::Tool(tool),
        }) = self.items.get_mut(index)
        {
            tool.output
                .get_or_insert_with(String::new)
                .push_str(output_delta);
            self.mutate_item(index);
            self.follow_live_updates_from_composer();
        }
    }

    pub fn record_tool_session_update(
        &mut self,
        tool_id: &str,
        failed: bool,
        output_delta: Option<String>,
        still_running: bool,
    ) {
        let Some(index) = self.tool_indices.get(tool_id).copied() else {
            return;
        };
        if let Some(TimelineItem {
            kind: TimelineItemKind::Tool(tool),
        }) = self.items.get_mut(index)
        {
            tool.status = if failed {
                ToolTimelineStatus::Failed
            } else if still_running {
                ToolTimelineStatus::Running
            } else {
                ToolTimelineStatus::Completed
            };
            tool.mark_finished_if_terminal();
            if let Some(delta) = output_delta
                .as_deref()
                .filter(|text| !text.trim().is_empty())
            {
                append_tool_output(&mut tool.output, delta);
            }
            if failed {
                self.invalidate_terminal_cache();
            }
            self.mutate_item(index);
            self.follow_live_updates_from_composer();
        }
    }

    pub fn record_tool_delta(&mut self, tool_id: &str, arguments_delta: &str) {
        let index = if let Some(index) = self.tool_indices.get(tool_id).copied() {
            index
        } else {
            let entry = fallback_entry(format!("tool {}", short_id(tool_id)));
            self.record_tool_requested(tool_id.to_string(), entry);
            self.tool_indices.get(tool_id).copied().unwrap_or(0)
        };
        if let Some(TimelineItem {
            kind: TimelineItemKind::Tool(tool),
        }) = self.items.get_mut(index)
        {
            tool.entry.arguments.push_str(arguments_delta);
            self.mutate_item(index);
            self.follow_live_updates_from_composer();
        }
    }

    pub fn record_tool_completed(&mut self, tool_id: &str, failed: bool, output: Option<String>) {
        let index = if let Some(index) = self.tool_indices.get(tool_id).copied() {
            index
        } else {
            let entry = fallback_entry(format!("tool {}", short_id(tool_id)));
            self.record_tool_requested(tool_id.to_string(), entry);
            self.tool_indices.get(tool_id).copied().unwrap_or(0)
        };
        if let Some(TimelineItem {
            kind: TimelineItemKind::Tool(tool),
        }) = self.items.get_mut(index)
        {
            tool.status = if failed {
                ToolTimelineStatus::Failed
            } else {
                ToolTimelineStatus::Completed
            };
            tool.mark_finished_if_terminal();
            tool.output = output.filter(|text| !text.trim().is_empty());
            if failed {
                self.invalidate_terminal_cache();
            } else {
                let paths = tool_image_paths(
                    &self.image_origin,
                    &tool.entry.name,
                    &tool.entry.arguments,
                    tool.output.as_deref(),
                );
                if !paths.is_empty() {
                    self.image_previews.attach(index, paths);
                    // Attaching previews can evict an older item's previews.
                    self.invalidate_render_cache();
                }
            }
            self.mutate_item(index);
            self.follow_live_updates_from_composer();
        }
    }

    /// Close MCP calls whose result can no longer arrive because the turn ended.
    pub fn stop_running_mcp_calls(&mut self) {
        let running = self
            .items
            .iter()
            .filter_map(|item| match &item.kind {
                TimelineItemKind::Tool(tool)
                    if tool.status == ToolTimelineStatus::Running
                        && is_mcp_tool(&tool.entry.name) =>
                {
                    Some(tool.tool_id.clone())
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        for id in running {
            self.record_tool_completed(&id, true, Some("Stopped before a result arrived.".into()));
        }
    }

    /// Record a live `agent_swarm` progress tick on its tool row so a running
    /// swarm shows "swarm: N/total done" until the final result grid arrives.
    pub fn record_agent_swarm_progress(
        &mut self,
        tool_id: &str,
        snapshot: roder_api::subagents::AgentSwarmProgressSnapshot,
    ) {
        let Some(index) = self.tool_indices.get(tool_id).copied() else {
            return;
        };
        if let Some(TimelineItem {
            kind: TimelineItemKind::Tool(tool),
        }) = self.items.get_mut(index)
        {
            tool.swarm_progress = Some(snapshot);
            self.mutate_item(index);
        }
    }

    pub fn record_subagent_trace_created(&mut self, summary: SubagentTraceSummary) {
        if let Some(index) = self.subagent_trace_indices.get(&summary.trace_id).copied() {
            if let Some(TimelineItem {
                kind: TimelineItemKind::SubagentTrace(trace),
            }) = self.items.get_mut(index)
            {
                trace.update_summary(summary);
                self.mutate_item(index);
            }
            return;
        }

        let index = self.items.len();
        self.subagent_trace_indices
            .insert(summary.trace_id.clone(), index);
        self.items.push(TimelineItem {
            kind: TimelineItemKind::SubagentTrace(Box::new(SubagentTraceRow::new(summary))),
        });
        self.invalidate_after_append();
        self.follow_live_updates_from_composer();
    }

    pub fn record_subagent_trace_delta(&mut self, delta: SubagentTraceDelta) {
        if let Some(index) = self.subagent_trace_indices.get(&delta.trace_id).copied()
            && let Some(TimelineItem {
                kind: TimelineItemKind::SubagentTrace(trace),
            }) = self.items.get_mut(index)
        {
            trace.push_delta(delta);
            self.mutate_item(index);
            self.follow_live_updates_from_composer();
        }
    }

    pub fn record_subagent_trace_status(
        &mut self,
        trace_id: &str,
        status: SubagentTraceStatus,
        detail: Option<String>,
    ) {
        if let Some(index) = self.subagent_trace_indices.get(trace_id).copied()
            && let Some(TimelineItem {
                kind: TimelineItemKind::SubagentTrace(trace),
            }) = self.items.get_mut(index)
        {
            trace.update_status(status, detail);
            self.mutate_item(index);
            self.follow_live_updates_from_composer();
        }
    }

    pub fn record_subagent_trace_completed(&mut self, summary: SubagentTraceSummary) {
        self.record_subagent_trace_terminal(summary);
    }

    pub fn record_subagent_trace_failed(&mut self, summary: SubagentTraceSummary) {
        self.record_subagent_trace_terminal(summary);
    }

    pub fn record_plan_review_created(&mut self, review: roder_api::plan_review::PlanReview) {
        let index = self.items.len();
        self.plan_review_indices.insert(review.id.clone(), index);
        self.items.push(TimelineItem {
            kind: TimelineItemKind::PlanReview(Box::new(PlanReviewRow::new(review))),
        });
        self.invalidate_after_append();
        self.follow_live_updates_from_composer();
    }

    pub fn record_plan_review_status(
        &mut self,
        review_id: &str,
        status: roder_api::plan_review::PlanReviewStatus,
    ) {
        if let Some(index) = self.plan_review_indices.get(review_id).copied()
            && let Some(TimelineItem {
                kind: TimelineItemKind::PlanReview(row),
            }) = self.items.get_mut(index)
        {
            row.update_status(status);
            self.mutate_item(index);
            self.follow_live_updates_from_composer();
        }
    }

    pub fn record_plan_review_comment(&mut self, comment: roder_api::plan_review::PlanComment) {
        if let Some(index) = self.plan_review_indices.get(&comment.review_id).copied()
            && let Some(TimelineItem {
                kind: TimelineItemKind::PlanReview(row),
            }) = self.items.get_mut(index)
        {
            row.push_comment(comment);
            self.mutate_item(index);
            self.follow_live_updates_from_composer();
        }
    }

    pub fn record_plan_review_rewrite(&mut self, rewrite: roder_api::plan_review::PlanRewrite) {
        if let Some(index) = self.plan_review_indices.get(&rewrite.review_id).copied()
            && let Some(TimelineItem {
                kind: TimelineItemKind::PlanReview(row),
            }) = self.items.get_mut(index)
        {
            row.push_rewrite(rewrite);
            self.mutate_item(index);
            self.follow_live_updates_from_composer();
        }
    }

    pub fn record_hunk(&mut self, _hunk: roder_api::plan_review::HunkRecord) {
        // Hunk records are rollback metadata; rendering them produced noisy restore rows.
    }

    pub(super) fn collapse_previous_shell_tools(&mut self) {
        let mut changed = false;
        for item in &self.items {
            let TimelineItemKind::Tool(tool) = &item.kind else {
                continue;
            };
            if is_shell_like_tool(&tool.entry.name) && self.fold_state.is_expanded(&tool.tool_id) {
                self.fold_state.set_expanded(tool.tool_id.clone(), false);
                changed = true;
            }
        }
        if changed {
            self.invalidate_render_cache();
        }
    }

    pub(super) fn record_subagent_trace_terminal(&mut self, summary: SubagentTraceSummary) {
        if let Some(index) = self.subagent_trace_indices.get(&summary.trace_id).copied()
            && let Some(TimelineItem {
                kind: TimelineItemKind::SubagentTrace(trace),
            }) = self.items.get_mut(index)
        {
            trace.update_summary(summary);
            self.mutate_item(index);
            self.follow_live_updates_from_composer();
            return;
        }
        self.record_subagent_trace_created(summary);
    }
}

impl ToolTimelineTool {
    pub(super) fn detail(&self) -> Option<ToolDetail> {
        let (command, arguments) = if is_mcp_tool(&self.entry.name) {
            // An MCP argument named `query` or `input` is not a command.
            let arguments = self.entry.arguments.trim();
            let arguments = if arguments == "{}" { "" } else { arguments };
            (None, arguments.to_string())
        } else if is_shell_like_tool(&self.entry.name) {
            command_and_arguments(&self.entry.arguments)
        } else {
            return None;
        };
        Some(ToolDetail {
            tool_id: Some(self.tool_id.clone()),
            title: super::preview::tool_title(&self.entry.name),
            command,
            arguments,
            output: self.output.clone().filter(|text| !text.trim().is_empty()),
            failed: self.status == ToolTimelineStatus::Failed,
            running: self.status == ToolTimelineStatus::Running,
        })
    }
}

/// Tools from MCP servers are named `mcp__<server>__<tool>`.
pub(super) fn is_mcp_tool(name: &str) -> bool {
    name.starts_with("mcp__")
}

pub(in crate::app) fn is_shell_like_tool(name: &str) -> bool {
    if is_mcp_tool(name) {
        return false;
    }
    let normalized = name.to_ascii_lowercase();
    normalized == "shell"
        || normalized == "exec"
        || normalized == "command"
        || normalized.ends_with("_shell")
        || normalized.ends_with(".shell")
        || normalized.contains("shell_command")
        || normalized.contains("exec_command")
}

impl ToolTimelineTool {
    pub(super) fn can_expand(&self) -> bool {
        self.output
            .as_deref()
            .is_some_and(|out| !out.trim().is_empty())
            || is_mcp_tool(&self.entry.name)
            || (is_shell_like_tool(&self.entry.name) && self.shell_command().is_some())
    }

    pub(super) fn headline(&self, command: Option<&str>) -> (String, String) {
        if let Some(command) = command {
            let summary = super::shell_summary::summarize(command);
            (summary.action.into(), summary.detail)
        } else if is_shell_like_tool(&self.entry.name) {
            ("Run".into(), "shell command".into())
        } else {
            (
                super::preview::tool_title(&self.entry.name),
                super::args::format_tool_arguments(&self.entry.arguments),
            )
        }
    }

    pub(super) fn shell_command(&self) -> Option<String> {
        let text = self.entry.arguments.trim();
        if text.is_empty() {
            return None;
        }
        match serde_json::from_str::<Value>(text) {
            Ok(value) => command_from_json(&value),
            Err(_) if !text.starts_with('{') => Some(text.to_string()),
            Err(_) => None,
        }
    }
}

pub(super) fn command_and_arguments(arguments: &str) -> (Option<String>, String) {
    let trimmed = arguments.trim();
    if trimmed.is_empty() || trimmed == "{}" {
        return (None, String::new());
    }

    let Ok(mut value) = serde_json::from_str::<Value>(trimmed) else {
        return if trimmed.starts_with('{') {
            (None, trimmed.to_string())
        } else {
            (Some(trimmed.to_string()), String::new())
        };
    };

    let command = command_field(&value).map(|(key, command)| (key, command.to_string()));
    if let Some((key, _)) = &command
        && let Some(object) = value.as_object_mut()
    {
        object.remove(*key);
    }
    let arguments = if value.as_object().is_some_and(|object| object.is_empty()) {
        String::new()
    } else {
        value.to_string()
    };
    (command.map(|(_, command)| command), arguments)
}

pub(super) fn command_from_json(value: &Value) -> Option<String> {
    command_field(value).map(|(_, command)| command.to_string())
}

fn command_field(value: &Value) -> Option<(&'static str, &str)> {
    let object = value.as_object()?;
    for key in [
        "command",
        "cmd",
        "shell_command",
        "script",
        "input",
        "query",
    ] {
        if let Some(command) = object.get(key).and_then(Value::as_str)
            && !command.trim().is_empty()
        {
            return Some((key, command));
        }
    }
    None
}

pub(super) fn append_tool_output(output: &mut Option<String>, delta: &str) {
    if delta.trim() == "(no output)" && output.as_ref().is_some_and(|text| !text.trim().is_empty())
    {
        return;
    }
    let existing = output.get_or_insert_with(String::new);
    if !existing.is_empty() && !existing.ends_with('\n') {
        existing.push('\n');
    }
    existing.push_str(delta);
}

pub(super) fn shift_indices_after_removal<K>(
    indices: &mut HashMap<K, usize>,
    removed_index: usize,
) {
    for index in indices.values_mut() {
        if *index > removed_index {
            *index -= 1;
        }
    }
}
