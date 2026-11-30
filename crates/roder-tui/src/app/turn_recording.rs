use super::*;

pub(in crate::app) fn reasoning_heading_from_delta(delta: &str) -> Option<String> {
    delta
        .lines()
        .find(|line| !line.trim().is_empty())
        .and_then(parse_bold_heading_line)
}

pub(in crate::app) fn parse_bold_heading_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let inner = trimmed.strip_prefix("**")?.strip_suffix("**")?.trim();
    (!inner.is_empty()).then(|| inner.to_string())
}

pub(in crate::app) fn tool_entry_from_display_payload(
    tool_name: Option<String>,
    display_payload: Option<serde_json::Value>,
) -> ToolTimelineEntry {
    let name = tool_name.unwrap_or_else(|| "tool".to_string());
    let arguments = display_payload
        .map(|payload| {
            payload
                .get("arguments")
                .cloned()
                .unwrap_or(payload)
                .to_string()
        })
        .unwrap_or_default();
    ToolTimelineEntry::new(name, arguments)
}

pub(in crate::app) fn format_compaction_started(
    tokens_before: Option<u32>,
    item_count: Option<u64>,
) -> String {
    match (tokens_before, item_count) {
        (Some(tokens), Some(items)) => format!(
            "Compacting context... ({} items, ~{} tokens)",
            items,
            compact_token_count(u64::from(tokens))
        ),
        (Some(tokens), None) => format!(
            "Compacting context... (~{} tokens)",
            compact_token_count(u64::from(tokens))
        ),
        (None, Some(items)) => format!("Compacting context... ({items} items)"),
        (None, None) => "Compacting context...".to_string(),
    }
}

pub(in crate::app) fn format_compaction_completed(
    tokens_before: Option<u32>,
    tokens_after: Option<u32>,
    elapsed: Option<Duration>,
) -> String {
    let mut parts = Vec::new();
    match (tokens_before, tokens_after) {
        (Some(before), Some(after)) => parts.push(format!(
            "~{} → ~{} tokens",
            compact_token_count(u64::from(before)),
            compact_token_count(u64::from(after))
        )),
        (Some(before), None) => parts.push(format!(
            "~{} tokens before",
            compact_token_count(u64::from(before))
        )),
        (None, Some(after)) => parts.push(format!(
            "~{} tokens after",
            compact_token_count(u64::from(after))
        )),
        (None, None) => {}
    }
    if let Some(elapsed) = elapsed.filter(|elapsed| !elapsed.is_zero()) {
        parts.push(format_compaction_elapsed(elapsed));
    }
    if parts.is_empty() {
        "Context compacted.".to_string()
    } else {
        format!("Context compacted: {}.", parts.join(" · "))
    }
}

pub(in crate::app) fn format_compaction_elapsed(elapsed: Duration) -> String {
    let total_millis = elapsed.as_millis();
    if total_millis < 1_000 {
        format!("{total_millis}ms")
    } else if total_millis < 10_000 {
        format!("{:.1}s", total_millis as f64 / 1_000.0)
    } else {
        format!("{}s", elapsed.as_secs())
    }
}

pub(in crate::app) fn reasoning_tokens_from_provider_metadata(
    metadata: &serde_json::Value,
) -> Option<u32> {
    metadata
        .get("usage")
        .and_then(|usage| {
            usage
                .get("output_tokens_details")
                .or_else(|| usage.get("completion_tokens_details"))
        })
        .and_then(|details| {
            details
                .get("reasoning_tokens")
                .or_else(|| details.get("thinking_tokens"))
        })
        .and_then(serde_json::Value::as_u64)
        .and_then(|tokens| u32::try_from(tokens).ok())
}

pub(in crate::app) fn aggregated_output_from_tool_result(output: &str) -> Option<String> {
    let marker = "Output:\n";
    let (_, tail) = output.split_once(marker)?;
    let text = tail.trim_end().to_string();
    (!text.is_empty()).then_some(text)
}

pub(in crate::app) fn session_id_from_tool_result(output: &str) -> Option<u64> {
    output.lines().find_map(|line| {
        line.trim()
            .strip_prefix("Session id:")
            .and_then(|value| value.trim().parse::<u64>().ok())
    })
}

pub(in crate::app) fn session_id_from_tool_arguments(arguments: &str) -> Option<u64> {
    serde_json::from_str::<serde_json::Value>(arguments)
        .ok()?
        .get("session_id")?
        .as_u64()
}

pub(in crate::app) fn tool_result_is_running(output: &str) -> bool {
    output
        .lines()
        .any(|line| line.trim().eq_ignore_ascii_case("Status: running"))
}

pub(in crate::app) fn is_stdin_tool(name: &str) -> bool {
    let normalized = name.to_ascii_lowercase();
    normalized == "write_stdin"
        || normalized.ends_with(".write_stdin")
        || normalized.ends_with("_write_stdin")
}

pub(in crate::app) fn is_exec_session_tool(name: &str) -> bool {
    let normalized = name.to_ascii_lowercase();
    normalized == "exec_command"
        || normalized.ends_with(".exec_command")
        || normalized.ends_with("_exec_command")
}

pub(in crate::app) fn truncate_for_transcript(text: &str, max_chars: usize) -> String {
    let mut truncated = text.chars().take(max_chars).collect::<String>();
    if truncated.len() < text.len() {
        truncated.push_str("\n... output truncated ...");
    }
    truncated
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) fn record_error(&mut self, message: String) {
        self.timeline.push_error(message.clone());
        self.push_event(format!("error: {message}"));
    }

    pub(in crate::app) fn record_tool_requested_with_id(
        &mut self,
        tool_id: String,
        entry: ToolTimelineEntry,
    ) {
        if is_raw_tool_name(&entry.name) {
            self.tool_names.insert(tool_id.clone(), entry.name.clone());
        }
        if is_stdin_tool(&entry.name) {
            if let Some(session_id) = session_id_from_tool_arguments(&entry.arguments) {
                self.stdin_tool_sessions.insert(tool_id.clone(), session_id);
            }
            self.hidden_stdin_tools.insert(tool_id.clone());
            self.timeline.remove_tool(&tool_id);
            return;
        }
        self.timeline.record_tool_requested(tool_id, entry);
    }

    pub(in crate::app) fn record_tool_delta(&mut self, tool_id: &str, arguments_delta: &str) {
        if self.hidden_stdin_tools.contains(tool_id) {
            return;
        }
        self.timeline.record_tool_delta(tool_id, arguments_delta);
    }

    pub(in crate::app) fn record_tool_completed(
        &mut self,
        tool_id: &str,
        failed: bool,
        output: Option<String>,
    ) {
        let tool_name = self.tool_names.remove(tool_id);
        let hidden_stdin = self.hidden_stdin_tools.remove(tool_id);
        let raw_session_id = output.as_deref().and_then(session_id_from_tool_result);
        let raw_still_running = output.as_deref().is_some_and(tool_result_is_running);
        if hidden_stdin {
            if let Some(session_id) = self.stdin_tool_sessions.remove(tool_id).or(raw_session_id)
                && let Some(exec_tool_id) = self.exec_session_tools.get(&session_id).cloned()
            {
                let output_delta = output
                    .as_deref()
                    .and_then(aggregated_output_from_tool_result);
                if !raw_still_running {
                    self.exec_session_tools.remove(&session_id);
                }
                self.timeline.record_tool_session_update(
                    &exec_tool_id,
                    failed,
                    output_delta,
                    raw_still_running,
                );
                self.refresh_open_tool_detail(&exec_tool_id);
                return;
            }
            return;
        }
        if tool_name.as_deref().is_some_and(is_stdin_tool) {
            self.stdin_tool_sessions.remove(tool_id);
        }
        if !failed
            && tool_name.as_deref() == Some("update_plan")
            && let Some(text) = output.as_deref()
        {
            self.plan_panel.replace_from_update_plan_output(text);
        }
        if !failed
            && tool_name.as_deref() == Some("task_ledger.update")
            && let Some(text) = output.as_deref()
        {
            self.plan_panel.replace_from_task_ledger_output(text);
        }
        let timeline_output = if tool_name
            .as_deref()
            .is_some_and(tool_timeline::is_shell_like_tool)
        {
            output
                .as_deref()
                .and_then(aggregated_output_from_tool_result)
                .or(output)
        } else {
            output
        };
        let exec_session_is_running = tool_name.as_deref().is_some_and(is_exec_session_tool)
            && raw_session_id.is_some()
            && raw_still_running;
        if exec_session_is_running && let Some(session_id) = raw_session_id {
            self.exec_session_tools
                .insert(session_id, tool_id.to_string());
        }
        if exec_session_is_running {
            self.timeline
                .record_tool_session_update(tool_id, failed, timeline_output, true);
        } else {
            self.timeline
                .record_tool_completed(tool_id, failed, timeline_output);
        }
        self.refresh_open_tool_detail(tool_id);
    }

    pub(in crate::app) fn refresh_open_tool_detail(&mut self, tool_id: &str) {
        let should_refresh = self
            .tool_detail_modal
            .as_ref()
            .and_then(ToolDetailModal::tool_id)
            == Some(tool_id);
        if !should_refresh {
            return;
        }
        if let Some(detail) = self.timeline.detail_for_tool_id(tool_id)
            && let Some(modal) = self.tool_detail_modal.as_mut()
        {
            modal.update_detail(detail);
        }
    }

    pub(in crate::app) fn toggle_plan_panel(&mut self) {
        if self.plan_panel.is_empty() {
            return;
        }
        self.plan_panel.toggle();
        self.push_event(if self.plan_panel.is_visible() {
            "todos shown".to_string()
        } else {
            "todos hidden".to_string()
        });
    }

    pub(in crate::app) fn clear_compaction_progress(&mut self) {
        self.compaction_active = false;
        self.compaction_started_at = None;
        self.compaction_tokens_before = None;
    }

    pub(in crate::app) fn estimated_context_tokens(&self) -> Option<u32> {
        if self.context_window_tokens > 0 {
            return u32::try_from(self.context_window_tokens).ok();
        }
        if self.current_turn_total_tokens > 0 {
            return Some(self.current_turn_total_tokens);
        }
        None
    }

    pub(in crate::app) fn record_local_compaction_started(
        &mut self,
        tokens_before: u32,
        item_count: Option<u64>,
    ) {
        if !self.compaction_active {
            self.timeline
                .push_system(format_compaction_started(Some(tokens_before), item_count));
        }
        self.compaction_active = true;
        self.compaction_started_at = Some(Instant::now());
        self.compaction_tokens_before = Some(tokens_before);
    }

    pub(in crate::app) fn record_local_compaction_completed(
        &mut self,
        tokens_before: u32,
        tokens_after: u32,
        duration_ms: Option<u64>,
    ) {
        let elapsed = duration_ms
            .map(Duration::from_millis)
            .or_else(|| self.compaction_started_at.map(|started| started.elapsed()));
        self.timeline.push_system(format_compaction_completed(
            Some(tokens_before),
            Some(tokens_after),
            elapsed,
        ));
        self.clear_compaction_progress();
    }

    pub(in crate::app) fn record_compaction_progress(
        &mut self,
        progress: &roder_api::inference::CompactionProgress,
    ) {
        match progress.status.as_str() {
            "started" => {
                let tokens_before = progress
                    .tokens_before
                    .or_else(|| self.estimated_context_tokens());
                if !self.compaction_active {
                    self.timeline
                        .push_system(format_compaction_started(tokens_before, None));
                }
                self.compaction_active = true;
                self.compaction_started_at = Some(Instant::now());
                self.compaction_tokens_before = tokens_before;
            }
            "completed" => {
                if self.compaction_active || progress.tokens_after.is_some() {
                    let tokens_before = progress
                        .tokens_before
                        .or(self.compaction_tokens_before)
                        .or_else(|| self.estimated_context_tokens());
                    let elapsed = progress
                        .duration_ms
                        .map(Duration::from_millis)
                        .or_else(|| self.compaction_started_at.map(|started| started.elapsed()));
                    self.timeline.push_system(format_compaction_completed(
                        tokens_before,
                        progress.tokens_after,
                        elapsed,
                    ));
                }
                self.clear_compaction_progress();
            }
            other => {
                self.timeline
                    .push_system(format!("Context compaction {other}."));
                self.clear_compaction_progress();
            }
        }
    }

    pub(in crate::app) fn record_provider_metadata(&mut self, metadata: &serde_json::Value) {
        if self.agent_backend == AgentBackendChoice::ClaudeCode
            && let Some(caption) = metadata
                .get("claude_code_working_status")
                .and_then(serde_json::Value::as_str)
        {
            self.working_status_override = Some(caption.to_owned());
        }
        if let Some(tokens) = reasoning_tokens_from_provider_metadata(metadata) {
            self.current_turn_reasoning_tokens = Some(
                self.current_turn_reasoning_tokens
                    .unwrap_or_default()
                    .max(tokens),
            );
        }
    }

    pub(in crate::app) fn record_usage(&mut self, usage: TokenUsage) {
        self.context_breakdown.record_usage(&usage);
        record_usage_counters(
            &mut self.current_turn_input_tokens,
            &mut self.current_turn_output_tokens,
            &mut self.current_turn_total_tokens,
            &mut self.thread_tokens,
            &mut self.context_window_tokens,
            usage,
        );
    }

    pub(in crate::app) fn push_event(&mut self, event: String) {
        self.events.push(event);
        if self.events.len() > 12 {
            self.events.remove(0);
        }
    }
}
