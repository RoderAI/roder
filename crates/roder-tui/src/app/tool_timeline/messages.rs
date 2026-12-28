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
        if self.settings.stream_animation != settings.stream_animation {
            self.stream_effects.clear();
        }
        self.settings = settings;
        self.invalidate_terminal_cache();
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
        self.stop_scroll();
        self.focus = TimelineFocus::Timeline;
        self.selected = self.selectable_indices().last().copied();
        // Focusing a long reply must not jump to a tool several screens back.
        // Up can still select that tool explicitly.
        if self.auto_follow
            && !self.hit_rows.is_empty()
            && let Some(selected) = self.selected
            && !self.hit_rows.iter().any(|(_, index)| *index == selected)
        {
            self.selected = None;
        }
        self.auto_follow = self
            .selected
            .is_none_or(|index| index.checked_add(1) == Some(self.items.len()));
        self.invalidate_terminal_cache();
    }

    pub fn focus_composer(&mut self) {
        self.stop_scroll();
        self.focus = TimelineFocus::Composer;
        self.selected = None;
        self.auto_follow = true;
    }

    pub fn follow_latest(&mut self) {
        self.stop_scroll();
        self.auto_follow = true;
        self.selected = None;
    }

    pub fn scroll_offset(&self) -> usize {
        self.scroll_offset
    }

    // A resumed thread may have fewer history pages loaded than before.
    pub(in crate::app) fn saved_scroll(&self) -> Option<usize> {
        if self.auto_follow {
            return None;
        }
        self.pending_scroll_from_end.or_else(|| {
            (self.last_visual_height > 0)
                .then(|| self.last_visual_height.saturating_sub(self.scroll_offset))
        })
    }

    pub(in crate::app) fn restore_scroll(&mut self, from_end: usize) {
        self.focus = TimelineFocus::Timeline;
        self.scroll_to(0);
        self.pending_scroll_from_end = Some(from_end);
    }

    pub(in crate::app) fn refresh_scroll_anchor(&mut self, theme: Theme) {
        if let Some(area) = self.last_area
            && area.height > 0
            && !self.auto_follow
        {
            let _ = self.render_with_links(theme, area, 0);
        }
    }

    pub fn push_user(&mut self, text: impl Into<String>) {
        self.push_prompt(text.into(), NativePrompt::Submitted);
    }

    pub(in crate::app) fn push_prompt(&mut self, text: String, origin: NativePrompt) {
        self.stop_scroll();
        self.auto_follow = true;
        self.selected = None;
        self.push_item(TimelineItemKind::User(text, Vec::new(), origin));
    }

    pub fn attach_images_to_last_item(
        &mut self,
        paths: impl IntoIterator<Item = std::path::PathBuf>,
    ) {
        if let Some(index) = self.items.len().checked_sub(1) {
            let paths: Vec<_> = paths.into_iter().collect();
            if let TimelineItemKind::User(_, originals, _) = &mut self.items[index].kind {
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
    pub fn update_image_previews(&mut self, frame: Size) -> bool {
        let changed = self.image_previews.update(frame);
        if changed {
            self.invalidate_terminal_cache();
        }
        changed
    }

    pub fn advance_videos(&mut self, now: Instant) -> bool {
        self.image_previews.advance_videos(now)
    }

    pub fn next_video_frame_in(&self, now: Instant) -> Option<Duration> {
        self.image_previews.next_video_frame_in(now)
    }

    pub fn toggle_video(&mut self, id: u64) {
        self.image_previews.toggle_video(id, Instant::now());
    }

    /// Call outside drawing before showing any overlay. Protocol payloads can otherwise
    /// paint beyond a later Clear widget even though the buffer's cells look correct.
    pub fn set_image_previews_visible(&mut self, visible: bool) -> bool {
        let changed = self.image_previews.set_visible(visible);
        if changed {
            self.invalidate_terminal_cache();
        }
        changed
    }

    /// Render after the transcript Paragraph and before popups, using the same viewport.
    pub(in crate::app) fn render_image_previews(
        &self,
        frame: &mut ratatui::Frame<'_>,
        area: Rect,
        mouse: &mut MouseLayer,
    ) {
        if let Some(cache) = &self.render_cache {
            self.image_previews
                .render(frame, area, self.scroll_offset, mouse, |index| {
                    cache.items.get(index).and_then(|item| item.last_row)
                });
        }
    }

    pub(in crate::app) fn attach_embedded_images(&mut self, urls: impl Iterator<Item = String>) {
        let paths: Vec<_> = urls
            .filter_map(|url| self.stored_images.materialize(&url))
            .collect();
        if !paths.is_empty() {
            self.attach_images_to_last_item(paths);
        }
    }

    pub fn restore_user(
        &mut self,
        text: String,
        images: &[roder_api::transcript::InputImage],
        turn: Arc<str>,
    ) {
        let paths = self.stored_images.paths(images);
        self.push_prompt(text, NativePrompt::Saved(turn));
        self.attach_images_to_last_item(paths);
    }

    #[cfg(test)]
    pub fn push_assistant_delta(&mut self, text: &str, phase: Option<String>) {
        self.push_assistant_delta_immediate(text, phase);
    }

    pub fn push_assistant_delta_streaming(&mut self, text: &str, phase: Option<String>) {
        self.push_assistant_delta_at(text, phase, Instant::now());
    }

    #[cfg(test)]
    pub(in crate::app) fn push_assistant_delta_streaming_at(
        &mut self,
        text: &str,
        phase: Option<String>,
        now: Instant,
    ) {
        self.push_assistant_delta_at(text, phase, now);
    }

    #[cfg(test)]
    pub fn push_assistant_delta_immediate(&mut self, text: &str, phase: Option<String>) {
        if let Some(TimelineItem {
            kind: TimelineItemKind::Assistant(existing),
        }) = self.items.last_mut()
            && existing.accepts_delta(phase.as_deref())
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
            && existing.accepts_delta(phase.as_deref())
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

    /// Keep the next message out of this row even if nothing visible separates
    /// them, as with Claude Code's hidden `ToolSearch` calls.
    pub fn end_assistant_message(&mut self) {
        if let Some(TimelineItem {
            kind: TimelineItemKind::Assistant(message),
        }) = self.items.last_mut()
        {
            message.ended = true;
        }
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

    /// Feedback already conveyed by Flash's controls, such as the model picker.
    pub fn push_terminal_notice(&mut self, text: impl Into<String>) {
        self.push_item(TimelineItemKind::TerminalNotice(text.into()));
    }

    pub fn push_system(&mut self, text: impl Into<String>) {
        self.push_item(TimelineItemKind::System(text.into()));
    }

    pub fn start_compaction(&mut self, text: String) {
        self.push_item(TimelineItemKind::Compaction {
            text,
            running: true,
        });
    }

    pub fn push_compaction_result(&mut self, text: String) {
        self.push_item(TimelineItemKind::Compaction {
            text,
            running: false,
        });
    }

    pub fn finish_compaction(&mut self, text: String) {
        // Notices can arrive between the start and the result, and paging can
        // prepend older items. Find the pending marker rather than assuming last.
        if let Some(index) = self.items.iter().rposition(|item| {
            matches!(
                item.kind,
                TimelineItemKind::Compaction { running: true, .. }
            )
        }) {
            self.items[index].kind = TimelineItemKind::Compaction {
                text,
                running: false,
            };
            self.mutate_item(index);
        } else {
            self.push_compaction_result(text);
        }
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
        self.complete_reply(NativeCompletedReply {
            saved_turn: None,
            elapsed: Some(summary.wall_elapsed.unwrap_or(summary.elapsed)),
        });
        self.push_item(TimelineItemKind::TurnCompleted(summary));
        if let Some(selected) = self.selected
            && matches!(
                self.items.get(selected).map(|item| &item.kind),
                Some(TimelineItemKind::Tool(_))
            )
        {
            let visibility = self.tool_visibility();
            if visibility.visible.binary_search(&selected).is_err()
                && let Some(anchor) = (0..=selected)
                    .rev()
                    .take_while(|&index| {
                        !matches!(
                            self.items[index].kind,
                            TimelineItemKind::User(..) | TimelineItemKind::TurnCompleted(_)
                        )
                    })
                    .find(|index| visibility.summaries.contains_key(index))
            {
                self.selected = Some(work_row(anchor));
                self.auto_follow = false;
            }
        }
    }

    fn complete_reply(&mut self, reply: NativeCompletedReply) {
        for (index, item) in self.items.iter_mut().enumerate().rev() {
            match &mut item.kind {
                TimelineItemKind::Assistant(message) => {
                    message.mark_completed(reply);
                    self.mutate_item(index);
                    break;
                }
                TimelineItemKind::User(..)
                | TimelineItemKind::TurnCompleted(_)
                | TimelineItemKind::Error(_) => break,
                _ => {}
            }
        }
    }

    pub fn flush_streaming_animation(&mut self) -> bool {
        self.update_streaming_animation(StreamAnimator::flush)
    }

    pub fn tick_streaming_animation(&mut self, now: Instant, width: u16) -> bool {
        self.stream_effects
            .tick(now, self.settings.stream_animation);
        let changed = self.update_streaming_animation(|animator| animator.tick(now, width));
        if changed {
            self.follow_live_updates_from_composer();
        }
        changed
    }

    pub fn has_streaming_animation(&self) -> bool {
        self.streaming_item.is_some() || self.stream_effects.is_active()
    }

    #[cfg(test)]
    pub(in crate::app) fn stream_effects_for_test(&self) -> &StreamEffects {
        &self.stream_effects
    }

    #[cfg(test)]
    pub(in crate::app) fn scroll_to_top_for_test(&mut self) {
        self.auto_follow = false;
        self.scroll_anchor = None;
        self.scroll_offset = 0;
    }

    #[cfg(test)]
    pub(in crate::app) fn forget_rebuilds(&mut self) {
        self.render_cache.as_mut().unwrap().rebuilt_from = usize::MAX;
    }

    #[cfg(test)]
    pub(in crate::app) fn rebuilt(&self) -> bool {
        self.render_cache.as_ref().unwrap().rebuilt_from != usize::MAX
    }

    /// Color newly streamed text. Call after the transcript is painted into `area`.
    pub fn paint_stream_effects(&self, buffer: &mut Buffer, area: Rect, theme: Theme) {
        let Some(cache) = &self.render_cache else {
            return;
        };
        self.stream_effects.paint(
            buffer,
            area,
            self.scroll_offset,
            self.settings.stream_animation,
            theme,
            |item| cache.message_rows(item),
        );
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
            if self.settings.stream_animation == StreamAnimation::Off {
                animator.take_revealed();
            } else {
                self.stream_effects.text_revealed(index);
            }
            self.mutate_item(index);
        }
        changed
    }

    pub(super) fn invalidate_render_cache(&mut self) {
        self.patches.invalidate();
        // Retain the source boundary and pending prepend offset even if an
        // image change or item removal requires rebuilding every native row.
        if let Some(snapshot) = self.native_cache.get_mut().unwrap() {
            snapshot.invalidate_from(0);
        }
        self.invalidate_terminal_cache();
    }

    pub(super) fn invalidate_terminal_cache(&mut self) {
        self.render_cache = None;
        self.render_dirty_from = None;
    }

    pub(super) fn mutate_item(&mut self, index: usize) {
        if let Some(item) = self.items.get(index) {
            self.patches.observe(&item.kind);
        }
        if let Some(snapshot) = self.native_cache.get_mut().unwrap() {
            snapshot.invalidate_from(index);
        }
        if self.render_cache.is_some() && index < self.items.len() {
            self.render_dirty_from = Some(
                self.render_dirty_from
                    .map_or(index, |previous| previous.min(index)),
            );
        }
    }

    pub(super) fn invalidate_after_append(&mut self) {
        self.invalidate_terminal_cache();
        self.mutate_item(self.items.len() - 1);
    }

    pub(super) fn push_item(&mut self, kind: TimelineItemKind) {
        self.items.push(TimelineItem { kind });
        self.invalidate_after_append();
        self.follow_live_updates_from_composer();
    }

    pub(super) fn follow_live_updates_from_composer(&mut self) {
        if self.focus == TimelineFocus::Composer {
            self.auto_follow = true;
        }
    }
}

impl TimelineItem {
    pub(super) fn animator_mut(&mut self) -> Option<&mut StreamAnimator> {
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
        // Models end a block with blank lines. The box has its own padding.
        return lines[heading_index..].join("\n").trim_end().to_string();
    }
    let body_start = lines
        .iter()
        .enumerate()
        .skip(heading_index + 1)
        .find_map(|(index, line)| (!line.trim().is_empty()).then_some(index))
        .unwrap_or(lines.len());
    lines[body_start..].join("\n").trim_end().to_string()
}

#[allow(dead_code)]
impl TimelineItem {
    pub(super) fn transcript_text(&self) -> Option<&str> {
        match &self.kind {
            TimelineItemKind::User(text, ..)
            | TimelineItemKind::TerminalNotice(text)
            | TimelineItemKind::System(text)
            | TimelineItemKind::Compaction { text, .. }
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
