use super::*;

impl TimelineState {
    pub fn new(scroll_settings: ScrollSettings, settings: TimelineSettings) -> Self {
        Self {
            scroll_accel: ScrollAccelState::new(scroll_settings),
            settings,
            ..Self::default()
        }
    }

    pub fn set_settings(&mut self, settings: TimelineSettings) {
        self.settings = settings;
        self.invalidate_render_cache();
    }

    pub fn focus(&self) -> TimelineFocus {
        self.focus
    }

    pub(in crate::app) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn is_focused(&self) -> bool {
        self.focus == TimelineFocus::Timeline
    }

    pub fn focus_latest(&mut self) {
        self.focus = TimelineFocus::Timeline;
        self.selected = self.selectable_indices().last().copied();
        self.auto_follow = self
            .selected
            .is_none_or(|index| index + 1 == self.items.len());
        self.invalidate_render_cache();
    }

    pub fn focus_composer(&mut self) {
        self.focus = TimelineFocus::Composer;
        self.selected = None;
        self.auto_follow = true;
    }

    pub fn follow_latest(&mut self) {
        self.auto_follow = true;
        self.selected = None;
    }

    pub fn scroll_offset(&self) -> usize {
        self.scroll_offset
    }

    pub fn prepend_system(&mut self, text: impl Into<String>) {
        self.prepend_item(TimelineItemKind::System(text.into()));
    }

    pub fn preserve_scroll_after_prepend(
        &mut self,
        before_scroll: usize,
        added_visual_rows: usize,
    ) {
        if !self.auto_follow {
            self.scroll_offset = before_scroll.saturating_add(added_visual_rows);
        }
    }

    pub fn last_viewport_height(&self) -> u16 {
        self.last_viewport_height
    }

    pub fn visual_height(&self) -> usize {
        self.render_cache
            .as_ref()
            .map(|cache| cache.visual_height)
            .unwrap_or_default()
    }

    pub fn push_user(&mut self, text: impl Into<String>) {
        self.auto_follow = true;
        self.selected = None;
        self.push_item(TimelineItemKind::User(text.into(), Vec::new()));
    }

    pub fn attach_images_to_last_item(
        &mut self,
        paths: impl IntoIterator<Item = std::path::PathBuf>,
    ) {
        if let Some(index) = self.items.len().checked_sub(1) {
            let paths: Vec<_> = paths.into_iter().collect();
            if let TimelineItemKind::User(_, originals) = &mut self.items[index].kind {
                originals.clone_from(&paths);
            }
            self.image_previews.attach(index, paths);
            self.invalidate_render_cache();
        }
    }

    pub fn set_image_origin(&mut self, origin: ImageOrigin) {
        if self.image_origin != origin {
            // A retargeted timeline must not retain pixels decoded from its previous origin.
            self.image_previews = ImagePreviews::default();
            self.image_origin = origin;
            self.invalidate_render_cache();
        }
    }

    /// Poll image work from the update loop; rendering never opens or decodes files.
    pub fn update_image_previews(&mut self, width: u16) -> bool {
        let changed = self.image_previews.update(width);
        if changed {
            self.invalidate_render_cache();
        }
        changed
    }

    /// Call outside drawing before showing any overlay. Protocol payloads can otherwise
    /// paint beyond a later Clear widget even though the buffer's cells look correct.
    pub fn set_image_previews_visible(&mut self, visible: bool) -> bool {
        let changed = self.image_previews.set_visible(visible);
        if changed {
            self.invalidate_render_cache();
        }
        changed
    }

    /// Render after the transcript Paragraph and before popups, using the same viewport.
    pub fn render_image_previews(&self, frame: &mut ratatui::Frame<'_>, area: Rect) {
        if let Some(cache) = &self.render_cache {
            self.image_previews
                .render(frame, area, self.scroll_offset, |index| {
                    cache.items.get(index).and_then(|item| item.last_row)
                });
        }
    }

    pub fn restore_user(
        &mut self,
        text: String,
        images: &[roder_api::transcript::InputImage],
        prepend: bool,
    ) {
        let paths = self.stored_images.paths(images);
        if prepend {
            self.prepend_item(TimelineItemKind::User(text, paths.clone()));
            self.image_previews.attach(0, paths);
        } else {
            self.push_user(text);
            self.attach_images_to_last_item(paths);
        }
    }

    pub fn prepend_assistant(&mut self, text: impl Into<String>, phase: Option<String>) {
        self.prepend_item(TimelineItemKind::Assistant(AssistantMessage::complete(
            text.into(),
            phase,
        )));
    }

    pub fn prepend_reasoning(&mut self, text: impl Into<String>) {
        self.prepend_item(TimelineItemKind::Reasoning(AnimatedMessage::complete(
            text.into(),
        )));
    }

    pub fn prepend_error(&mut self, text: impl Into<String>) {
        self.prepend_item(TimelineItemKind::Error(text.into()));
    }

    #[cfg(test)]
    pub fn push_assistant_delta(&mut self, text: &str, phase: Option<String>) {
        self.push_assistant_delta_immediate(text, phase);
    }

    pub fn push_assistant_delta_streaming(&mut self, text: &str, phase: Option<String>) {
        self.push_assistant_delta_at(text, phase, Instant::now());
    }

    #[cfg(test)]
    pub(super) fn push_assistant_delta_streaming_at(
        &mut self,
        text: &str,
        phase: Option<String>,
        now: Instant,
    ) {
        self.push_assistant_delta_at(text, phase, now);
    }

    pub fn push_assistant_delta_immediate(&mut self, text: &str, phase: Option<String>) {
        if let Some(TimelineItem {
            kind: TimelineItemKind::Assistant(existing),
        }) = self.items.last_mut()
            && existing.phase == phase
        {
            existing.text.push_str(text);
            existing.sync_animation();
            self.refresh_last_message();
            self.follow_live_updates_from_composer();
            return;
        }
        self.flush_streaming_animation();
        self.push_item(TimelineItemKind::Assistant(AssistantMessage::complete(
            text.to_string(),
            phase,
        )));
    }

    pub(super) fn push_assistant_delta_at(
        &mut self,
        text: &str,
        phase: Option<String>,
        now: Instant,
    ) {
        if let Some(TimelineItem {
            kind: TimelineItemKind::Assistant(existing),
        }) = self.items.last_mut()
            && existing.phase == phase
        {
            existing.push_delta(text, now);
            self.refresh_last_message();
            self.follow_live_updates_from_composer();
            return;
        }
        self.flush_streaming_animation();
        self.push_item(TimelineItemKind::Assistant(AssistantMessage::streaming(
            text, phase, now,
        )));
        self.refresh_last_message();
    }

    pub fn push_reasoning_delta(&mut self, text: &str) {
        if let Some(TimelineItem {
            kind: TimelineItemKind::Reasoning(existing),
        }) = self.items.last_mut()
        {
            existing.text.push_str(text);
            existing.sync_animation();
            self.refresh_last_message();
            self.follow_live_updates_from_composer();
            return;
        }
        self.flush_streaming_animation();
        self.push_item(TimelineItemKind::Reasoning(AnimatedMessage::complete(text)));
    }

    pub fn push_reasoning_delta_streaming(&mut self, text: &str) {
        self.push_reasoning_delta_streaming_at(text, Instant::now());
    }

    #[cfg(test)]
    pub(super) fn push_reasoning_delta_streaming_at_for_test(&mut self, text: &str, now: Instant) {
        self.push_reasoning_delta_streaming_at(text, now);
    }

    pub(super) fn push_reasoning_delta_streaming_at(&mut self, text: &str, now: Instant) {
        if let Some(TimelineItem {
            kind: TimelineItemKind::Reasoning(existing),
        }) = self.items.last_mut()
        {
            existing.push_delta(text, now);
            self.refresh_last_message();
            self.follow_live_updates_from_composer();
            return;
        }
        self.flush_streaming_animation();
        self.push_item(TimelineItemKind::Reasoning(AnimatedMessage::streaming(
            text, now,
        )));
        self.refresh_last_message();
    }

    pub fn latest_reasoning_heading(&self) -> Option<String> {
        self.items.iter().rev().find_map(|item| match &item.kind {
            TimelineItemKind::Reasoning(message) => reasoning_heading(&message.text),
            _ => None,
        })
    }

    pub fn push_resume_notice(&mut self, text: impl Into<String>) {
        self.push_item(TimelineItemKind::ResumeNotice(text.into()));
    }

    pub fn push_system(&mut self, text: impl Into<String>) {
        self.push_item(TimelineItemKind::System(text.into()));
    }

    pub fn push_error(&mut self, text: impl Into<String>) {
        self.push_item(TimelineItemKind::Error(text.into()));
    }

    pub fn push_shell(&mut self, command: impl Into<String>) {
        self.push_item(TimelineItemKind::Shell(command.into()));
    }

    pub fn push_shell_output(&mut self, output: impl Into<String>) {
        self.push_item(TimelineItemKind::ShellOutput(output.into()));
    }

    pub fn push_turn_completed(&mut self, summary: TurnCompletedSummary) {
        self.flush_streaming_animation();
        self.push_item(TimelineItemKind::TurnCompleted(summary));
    }

    pub fn flush_streaming_animation(&mut self) -> bool {
        self.update_streaming_animation(StreamAnimator::flush)
    }

    pub fn tick_streaming_animation(&mut self, now: Instant, width: u16) -> bool {
        let changed = self.update_streaming_animation(|animator| animator.tick(now, width));
        if changed {
            self.follow_live_updates_from_composer();
        }
        changed
    }

    pub fn has_streaming_animation(&self) -> bool {
        self.streaming_item.is_some()
    }

    fn refresh_last_message(&mut self) {
        let index = self.items.len() - 1;
        if let Some(animator) = self.items[index].animator_mut() {
            if animator.is_animating() {
                debug_assert!(self.streaming_item.is_none_or(|active| active == index));
                self.streaming_item = Some(index);
            } else if self.streaming_item == Some(index) {
                self.streaming_item = None;
            }
        }
        self.mutate_item(index);
    }

    fn update_streaming_animation(
        &mut self,
        update: impl FnOnce(&mut StreamAnimator) -> bool,
    ) -> bool {
        let Some(index) = self.streaming_item.take() else {
            return false;
        };
        let Some(animator) = self.items[index].animator_mut() else {
            return false;
        };
        let changed = update(animator);
        self.streaming_item = animator.is_animating().then_some(index);
        if changed {
            self.mutate_item(index);
        }
        changed
    }

    pub(super) fn invalidate_render_cache(&mut self) {
        self.render_cache = None;
        self.render_dirty_from = None;
    }

    pub(super) fn mutate_item(&mut self, index: usize) {
        if self.render_cache.is_some() && index < self.items.len() {
            self.render_dirty_from = Some(
                self.render_dirty_from
                    .map_or(index, |previous| previous.min(index)),
            );
        }
    }

    pub(super) fn prepend_item(&mut self, kind: TimelineItemKind) {
        self.items.insert(0, TimelineItem { kind });
        self.streaming_item = self.streaming_item.map(|index| index + 1);
        self.image_previews.prepend();
        self.selected = self.selected.map(|index| {
            if index == TOOL_OVERFLOW_INDEX {
                index
            } else {
                index + 1
            }
        });
        self.rebuild_item_indices();
        self.invalidate_render_cache();
    }

    pub(super) fn rebuild_item_indices(&mut self) {
        self.tool_indices.clear();
        self.subagent_trace_indices.clear();
        self.plan_review_indices.clear();
        for (index, item) in self.items.iter().enumerate() {
            match &item.kind {
                TimelineItemKind::Tool(tool) => {
                    self.tool_indices.insert(tool.tool_id.clone(), index);
                }
                TimelineItemKind::SubagentTrace(trace) => {
                    self.subagent_trace_indices
                        .insert(trace.trace_id().to_string(), index);
                }
                TimelineItemKind::PlanReview(review) => {
                    self.plan_review_indices
                        .insert(review.review_id().to_string(), index);
                }
                _ => {}
            }
        }
    }

    pub(super) fn push_item(&mut self, kind: TimelineItemKind) {
        self.items.push(TimelineItem { kind });
        self.invalidate_render_cache();
        self.follow_live_updates_from_composer();
    }

    pub(super) fn follow_live_updates_from_composer(&mut self) {
        if self.focus == TimelineFocus::Composer {
            self.auto_follow = true;
        }
    }
}

impl TimelineItem {
    fn animator_mut(&mut self) -> Option<&mut StreamAnimator> {
        match &mut self.kind {
            TimelineItemKind::Assistant(message) => Some(&mut message.animator),
            TimelineItemKind::Reasoning(message) => Some(&mut message.animator),
            _ => None,
        }
    }
}

pub(super) fn reasoning_heading(text: &str) -> Option<String> {
    text.lines()
        .find(|line| !line.trim().is_empty())
        .and_then(parse_bold_heading_line)
}

pub(in crate::app) fn reasoning_visible_body(text: &str) -> String {
    let lines = text.lines().collect::<Vec<_>>();
    let Some(heading_index) = lines.iter().position(|line| !line.trim().is_empty()) else {
        return String::new();
    };
    if parse_bold_heading_line(lines[heading_index]).is_none() {
        return text.to_string();
    }
    let body_start = lines
        .iter()
        .enumerate()
        .skip(heading_index + 1)
        .find_map(|(index, line)| (!line.trim().is_empty()).then_some(index))
        .unwrap_or(lines.len());
    lines[body_start..].join("\n")
}

#[allow(dead_code)]
impl TimelineItem {
    pub(super) fn transcript_text(&self) -> Option<&str> {
        match &self.kind {
            TimelineItemKind::User(text, _)
            | TimelineItemKind::ResumeNotice(text)
            | TimelineItemKind::System(text)
            | TimelineItemKind::Error(text)
            | TimelineItemKind::Shell(text)
            | TimelineItemKind::ShellOutput(text) => Some(text),
            TimelineItemKind::Assistant(message) => Some(&message.text),
            TimelineItemKind::Reasoning(message) => Some(&message.text),
            TimelineItemKind::Tool(_)
            | TimelineItemKind::SubagentTrace(_)
            | TimelineItemKind::PlanReview(_)
            | TimelineItemKind::TurnCompleted(_) => None,
        }
    }
}

pub(super) fn parse_bold_heading_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let inner = trimmed.strip_prefix("**")?.strip_suffix("**")?.trim();
    (!inner.is_empty()).then(|| inner.to_string())
}

pub(super) fn should_separate_items(current: &TimelineItem, next: &TimelineItem) -> bool {
    match (&current.kind, &next.kind) {
        (TimelineItemKind::Tool(_), TimelineItemKind::Tool(_)) => false,
        (TimelineItemKind::SubagentTrace(_), TimelineItemKind::SubagentTrace(_)) => false,
        (TimelineItemKind::Assistant(message), TimelineItemKind::Tool(_)) => !message
            .phase
            .as_deref()
            .is_some_and(|phase| !phase.is_empty() && phase != "final_answer"),
        _ => true,
    }
}
