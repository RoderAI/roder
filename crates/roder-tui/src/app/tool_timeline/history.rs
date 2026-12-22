use roder_protocol::{Item, ThreadItemStatus};

use super::*;
use crate::app::{
    file_context, is_stdin_tool,
    thread_resume::{ResumeItem, reasoning_blocks_text, routing_decision_summary},
};

impl AssistantMessage {
    fn restored(text: String, phase: Option<String>, reply: Option<NativeCompletedReply>) -> Self {
        let mut message = Self::complete(text, phase);
        if let Some(reply) = reply {
            message.mark_completed(reply);
        }
        message
    }
}

impl TimelineState {
    // Saved items are whole messages, not deltas. Two unphased messages
    // must not be concatenated across the progress / final answer boundary.
    pub(in crate::app) fn restore_assistant(
        &mut self,
        text: String,
        phase: Option<String>,
        reply: Option<NativeCompletedReply>,
    ) {
        self.push_item(TimelineItemKind::Assistant(AssistantMessage::restored(
            text, phase, reply,
        )));
    }

    /// Insert the page in chronological order. Moving the existing transcript and
    /// rebuilding all of its ID maps for each saved item stalls long threads.
    pub(in crate::app) fn prepend_history(&mut self, batch: Vec<ResumeItem>) {
        let mut items = Vec::with_capacity(batch.len());
        let mut previews = Vec::new();
        for saved in batch {
            let kind = match saved.item {
                Item::UserMessage { text, images, .. } => {
                    let paths = self.stored_images.paths(&images);
                    if !paths.is_empty() {
                        previews.push((items.len(), paths.clone()));
                    }
                    TimelineItemKind::User(
                        file_context::display(&text),
                        paths,
                        NativePrompt::Saved(saved.turn),
                    )
                }
                Item::AgentMessage { text, phase, .. } => TimelineItemKind::Assistant(
                    AssistantMessage::restored(text, phase, saved.completed_reply),
                ),
                Item::Reasoning {
                    content, summary, ..
                } => {
                    let text = reasoning_blocks_text(if content.is_empty() {
                        &summary
                    } else {
                        &content
                    });
                    if text.trim().is_empty() {
                        continue;
                    }
                    TimelineItemKind::Reasoning(AnimatedMessage::complete(text))
                }
                Item::ToolExecution {
                    id,
                    tool_name,
                    status,
                    input,
                    output,
                    error,
                    ..
                } => {
                    if is_stdin_tool(&tool_name) {
                        continue;
                    }
                    let arguments = input.as_ref().map(ToString::to_string).unwrap_or_default();
                    let output = error.or(output);
                    if status == ThreadItemStatus::Completed {
                        let paths = tool_image_paths(
                            &self.image_origin,
                            &tool_name,
                            &arguments,
                            output.as_deref(),
                        );
                        if !paths.is_empty() {
                            previews.push((items.len(), paths));
                        }
                    }
                    let status = match status {
                        ThreadItemStatus::InProgress => ToolTimelineStatus::Running,
                        ThreadItemStatus::Completed => ToolTimelineStatus::Completed,
                        ThreadItemStatus::Failed => ToolTimelineStatus::Failed,
                    };
                    // History has no timing information. Avoid a new live timer on replay.
                    let started_at = local_now();
                    TimelineItemKind::Tool(ToolTimelineTool {
                        tool_id: format!("history:{id}"),
                        entry: ToolTimelineEntry::new(tool_name, arguments),
                        status,
                        output,
                        started_at,
                        finished_at: Some(started_at),
                        swarm_progress: None,
                    })
                }
                Item::RoutingDecision { decision, .. } => {
                    TimelineItemKind::System(routing_decision_summary(&decision))
                }
                Item::Compaction { .. } => continue,
                Item::Error { message, .. } => TimelineItemKind::Error(message),
                Item::Raw { payload, .. } => {
                    let Some(text) = payload.as_str().filter(|text| !text.trim().is_empty()) else {
                        continue;
                    };
                    TimelineItemKind::System(text.to_owned())
                }
            };
            items.push(TimelineItem { kind });
        }
        let count = items.len();
        if count == 0 {
            return;
        }
        // Reuse the existing keys. Only tools in the older page add new IDs and
        // a more recent occurrence always wins if the same ID occurs twice.
        for index in self
            .tool_indices
            .values_mut()
            .chain(self.subagent_trace_indices.values_mut())
            .chain(self.plan_review_indices.values_mut())
        {
            *index += count;
        }
        for (index, item) in items.iter().enumerate().rev() {
            if let TimelineItemKind::Tool(tool) = &item.kind {
                self.tool_indices
                    .entry(tool.tool_id.clone())
                    .or_insert(index);
            }
        }
        self.items.splice(..0, items);
        self.patches.invalidate();
        if let Some(anchor) = &mut self.scroll_anchor {
            anchor.item += count;
        }
        self.streaming_item = self.streaming_item.map(|index| index + count);
        self.stream_effects.items_prepended(count);
        self.selected = self.selected.map(|index| shifted_item_index(index, count));
        self.image_previews.prepend(count);
        for (index, paths) in previews {
            self.image_previews.attach(index, paths);
        }
        self.invalidate_terminal_cache();
        if let Some(snapshot) = self.native_cache.get_mut().unwrap() {
            snapshot.prepend(count);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtered_batch_offsets_existing_tools_selection_and_stream_only_by_inserted_rows() {
        let mut timeline = TimelineState::default();
        timeline.record_tool_requested("live".into(), ToolTimelineEntry::new("read_file", "{}"));
        timeline.focus_latest();
        timeline.push_assistant_delta_streaming("work in progress", None);
        assert_eq!(timeline.selected, Some(0));
        assert_eq!(timeline.streaming_item, Some(1));
        timeline.prepend_history(vec![
            Item::UserMessage {
                id: "prompt".into(),
                text: "read a file".into(),
                images: vec![],
                status: None,
            }
            .into(),
            Item::Reasoning {
                id: "empty".into(),
                content: vec![],
                summary: vec![],
                status: None,
            }
            .into(),
            Item::ToolExecution {
                id: "old".into(),
                tool_call_id: "old-call".into(),
                tool_name: "read_file".into(),
                input: None,
                output: Some("older file".into()),
                error: None,
                status: ThreadItemStatus::Completed,
            }
            .into(),
        ]);
        assert_eq!(timeline.selected, Some(2));
        assert_eq!(timeline.streaming_item, Some(3));
        assert_eq!(timeline.tool_indices["history:old"], 1);
        assert_eq!(timeline.tool_indices["live"], 2);
        timeline.push_assistant_delta_streaming("…", None);
        timeline.flush_streaming_animation();
        assert_eq!(timeline.items.len(), 4);
        assert!(
            matches!(&timeline.items[3].kind, TimelineItemKind::Assistant(message) if message.text == "work in progress…")
        );
    }
}
