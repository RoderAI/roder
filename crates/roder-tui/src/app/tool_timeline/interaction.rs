use super::*;

impl TimelineState {
    pub fn handle_key(&mut self, key: KeyEvent) -> bool {
        self.stop_scroll();
        if let KeyCode::Char(ch @ ('[' | ']' | '{' | '}')) = key.code
            && (key.modifiers - KeyModifiers::SHIFT).is_empty()
        {
            self.jump_message(matches!(ch, ']' | '}'), matches!(ch, '{' | '}'));
            return true;
        }
        if key.modifiers.contains(KeyModifiers::SHIFT) {
            return false;
        }

        match key.code {
            KeyCode::Esc => {
                self.focus_composer();
                true
            }
            KeyCode::Char('j') | KeyCode::Down => {
                self.select_next();
                self.invalidate_terminal_cache();
                true
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.select_previous();
                self.invalidate_terminal_cache();
                true
            }
            KeyCode::PageDown => {
                self.scroll_by(self.page_scroll_rows());
                true
            }
            KeyCode::PageUp => {
                self.scroll_by(-self.page_scroll_rows());
                true
            }
            KeyCode::Home => {
                self.scroll_to(0);
                true
            }
            KeyCode::End => {
                self.auto_follow = true;
                self.selected = self.selectable_indices().last().copied();
                self.invalidate_terminal_cache();
                true
            }
            KeyCode::Enter => {
                self.toggle_selected_expansion();
                true
            }
            KeyCode::Char('p') => {
                let video = self
                    .selected
                    .and_then(|index| self.image_previews.video_id(index));
                if let Some(id) = video {
                    self.toggle_video(id);
                }
                video.is_some()
            }
            _ => false,
        }
    }

    pub fn handle_mouse(&mut self, event: MouseEvent) -> bool {
        match event.kind {
            MouseEventKind::ScrollDown => {
                self.focus = TimelineFocus::Timeline;
                self.scroll_by_wheel(ScrollDirection::Down);
                return true;
            }
            MouseEventKind::ScrollUp => {
                self.focus = TimelineFocus::Timeline;
                self.scroll_by_wheel(ScrollDirection::Up);
                return true;
            }
            MouseEventKind::Down(MouseButton::Left) | MouseEventKind::Down(MouseButton::Right) => {
                self.stop_scroll();
            }
            // A terminal click commonly arrives as Down followed by Up. Only the
            // Down edge should activate rows; otherwise a click on an already
            // expanded tool collapses on Down and immediately re-expands on Up.
            MouseEventKind::Up(MouseButton::Left) | MouseEventKind::Up(MouseButton::Right) => {
                return self.hit_rows.iter().any(|(row, _)| *row == event.row);
            }
            _ => return false,
        }
        let Some((_, index)) = self
            .hit_rows
            .iter()
            .find(|(row, _)| *row == event.row)
            .copied()
        else {
            return false;
        };
        if index == TOOL_OVERFLOW_INDEX {
            self.focus = TimelineFocus::Timeline;
            self.show_all_tools = true;
            self.auto_follow = false;
            return true;
        }
        if matches!(event.kind, MouseEventKind::Down(MouseButton::Right)) {
            return self.open_context_menu(index, event.column, event.row);
        }
        if work_anchor(index).is_some() {
            self.focus = TimelineFocus::Timeline;
            self.selected = Some(index);
            self.auto_follow = false;
            self.toggle_expansion(index);
            return true;
        }
        if self
            .items
            .get(index)
            .is_some_and(|item| self.item_is_foldable_assistant(item))
        {
            self.toggle_expansion(index);
            return true;
        }
        if !self
            .items
            .get(index)
            .is_some_and(|item| self.item_is_mouse_selectable(item))
        {
            return false;
        }
        let was_selected = self.selected == Some(index);
        self.focus = TimelineFocus::Timeline;
        self.selected = Some(index);
        self.auto_follow = index + 1 == self.items.len();
        if let Some(detail) = self.detail_for_index(index) {
            self.requested_detail = Some(detail);
            return true;
        }
        if was_selected && self.item_can_expand(index) {
            self.toggle_expansion(index);
        }
        true
    }

    pub fn take_requested_detail(&mut self) -> Option<ToolDetail> {
        self.requested_detail.take()
    }

    pub fn detail_for_tool_id(&self, tool_id: &str) -> Option<ToolDetail> {
        let index = self.tool_indices.get(tool_id).copied()?;
        self.detail_for_index(index)
    }

    #[allow(dead_code)]
    pub fn fold_state_record(
        &self,
        thread_id: impl Into<ThreadId>,
    ) -> anyhow::Result<ExtensionStateRecord> {
        TranscriptFoldStateCodec::thread(thread_id).encode(&self.fold_state)
    }

    #[allow(dead_code)]
    pub fn restore_fold_state_record(
        &mut self,
        record: &ExtensionStateRecord,
        thread_id: impl Into<ThreadId>,
    ) -> anyhow::Result<()> {
        self.fold_state = TranscriptFoldStateCodec::thread(thread_id).decode(record)?;
        self.invalidate_terminal_cache();
        Ok(())
    }

    #[allow(dead_code)]
    pub fn interactive_regions(
        &self,
        area: Rect,
        thread_id: &str,
        turn_id: &str,
    ) -> Vec<InteractiveRegion> {
        use std::collections::BTreeMap;

        let mut rows_by_index = BTreeMap::<usize, (u16, u16)>::new();
        for (row, index) in &self.hit_rows {
            rows_by_index
                .entry(*index)
                .and_modify(|range| range.1 = range.1.max(*row))
                .or_insert((*row, *row));
        }

        let mut regions = rows_by_index
            .into_iter()
            .filter_map(|(index, (start, end))| {
                let rect = RegionRect {
                    x: area.x,
                    y: start,
                    width: area.width,
                    height: end.saturating_sub(start).saturating_add(1),
                };
                let item = self.items.get(index)?;
                let mut regions = match item {
                    TimelineItem {
                        kind: TimelineItemKind::Tool(tool),
                    } => vec![crate::transcript::regions::tool_call_region(
                        format!("tool-call-{}", tool.tool_id),
                        rect,
                        10,
                        tool.tool_id.clone(),
                        self.fold_state.is_expanded(&tool.tool_id),
                    )],
                    _ => vec![crate::transcript::regions::transcript_message_region(
                        format!("transcript-message-{index}"),
                        rect,
                        0,
                        ThreadId::from(thread_id),
                        TurnId::from(turn_id),
                        index,
                    )],
                };
                if let Some(text) = item.transcript_text() {
                    for (link_index, link) in
                        crate::transcript::links::linkify_transcript_text(text)
                            .into_iter()
                            .enumerate()
                    {
                        match link {
                            crate::transcript::links::TranscriptLink::Url { text } => {
                                regions.push(crate::transcript::regions::url_region(
                                    format!("transcript-url-{index}-{link_index}"),
                                    rect,
                                    20,
                                    text,
                                ));
                            }
                            crate::transcript::links::TranscriptLink::FileReference {
                                path,
                                line,
                            } => regions.push(crate::transcript::regions::file_reference_region(
                                format!("transcript-file-{index}-{link_index}"),
                                rect,
                                20,
                                path,
                                line,
                            )),
                        }
                    }
                }
                Some(regions)
            })
            .flatten()
            .collect::<Vec<_>>();

        if let Some(context_menu) = &self.context_menu {
            regions.extend(context_menu.regions());
        }

        regions
    }

    pub(super) fn selectable_indices(&self) -> Vec<usize> {
        let visibility = self.tool_visibility();
        let mut indices = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            if visibility.summaries.contains_key(&index) {
                indices.push(work_row(index));
            }
            if matches!(item.kind, TimelineItemKind::Tool(_))
                && visibility.visible.binary_search(&index).is_err()
            {
                continue;
            }
            if self.item_is_selectable(item) {
                indices.push(index);
            }
        }
        indices
    }

    pub(super) fn item_is_selectable(&self, item: &TimelineItem) -> bool {
        item_is_non_message_selectable(item)
            || (self.settings.message_folding && item_is_foldable_message(item))
    }

    pub(super) fn item_is_mouse_selectable(&self, item: &TimelineItem) -> bool {
        if matches!(item.kind, TimelineItemKind::Assistant(_)) {
            return false;
        }
        self.item_is_selectable(item)
    }

    pub(super) fn item_is_foldable_assistant(&self, item: &TimelineItem) -> bool {
        self.settings.message_folding
            && matches!(item.kind, TimelineItemKind::Assistant(_))
            && item_is_foldable_message(item)
    }

    pub(super) fn select_next(&mut self) {
        let selectable = self.selectable_indices();
        if selectable.is_empty() {
            self.selected = None;
            return;
        }
        let next = match self.selected {
            Some(current) => selectable
                .iter()
                .position(|index| *index == current)
                .map(|position| (position + 1).min(selectable.len() - 1))
                .unwrap_or(selectable.len() - 1),
            None => selectable.len() - 1,
        };
        self.selected = Some(selectable[next]);
        self.auto_follow = self.selected == selectable.last().copied();
    }

    pub(super) fn select_previous(&mut self) {
        let selectable = self.selectable_indices();
        if selectable.is_empty() {
            self.selected = None;
            return;
        }
        let next = match self.selected {
            Some(current) => selectable
                .iter()
                .position(|index| *index == current)
                .map(|position| position.saturating_sub(1))
                .unwrap_or(selectable.len() - 1),
            None => selectable.len() - 1,
        };
        self.selected = Some(selectable[next]);
        self.auto_follow = false;
    }

    fn jump_message(&mut self, forward: bool, reply: bool) {
        let anchor = self.scroll_anchor;
        let mut candidates = self.items.iter().enumerate().filter_map(|(index, item)| {
            let matches = match &item.kind {
                TimelineItemKind::User(..) => !reply,
                TimelineItemKind::Assistant(message) => reply && message.completed_reply.is_some(),
                _ => false,
            };
            let ahead = anchor.is_some_and(|a| index > a.item || (index == a.item && a.offset < 0));
            let behind = anchor.is_none_or(|a| index < a.item || (index == a.item && a.offset > 0));
            (matches && if forward { ahead } else { behind }).then_some(index)
        });
        let target = if forward {
            candidates.next()
        } else {
            candidates.next_back()
        };
        if let Some(item) = target {
            self.selected = None;
            self.auto_follow = false;
            self.scroll_anchor = Some(layout::ScrollAnchor { item, offset: 0 });
        } else if forward {
            self.follow_latest();
        } else {
            self.scroll_to(0);
        }
    }

    pub(super) fn scroll_by(&mut self, amount: isize) {
        self.scroll_to(self.scroll_offset.saturating_add_signed(amount));
    }

    pub(super) fn scroll_by_wheel(&mut self, direction: ScrollDirection) {
        self.scroll_accel
            .wheel(direction, std::time::Instant::now());
    }

    /// Show the wheel movement due by `now`. Returns the signed rows moved.
    pub(in crate::app) fn advance_scroll(&mut self, now: std::time::Instant) -> isize {
        let rows = self.scroll_accel.advance(now);
        if rows != 0 {
            self.move_to(self.scroll_offset.saturating_add_signed(rows));
        }
        rows
    }

    pub(in crate::app) fn next_scroll_frame(
        &self,
        now: std::time::Instant,
    ) -> Option<std::time::Duration> {
        self.scroll_accel.next_frame(now)
    }

    pub(in crate::app) fn stop_scroll(&mut self) {
        self.scroll_accel.reset();
    }

    #[cfg(test)]
    pub(in crate::app) fn finish_scroll_for_test(&mut self) {
        let mut now = std::time::Instant::now();
        while self.next_scroll_frame(now).is_some() {
            self.advance_scroll(now);
            now += ScrollAccelState::FRAME;
        }
    }

    pub(super) fn page_scroll_rows(&self) -> isize {
        (self.last_viewport_height as isize)
            .saturating_sub(1)
            .max(MIN_PAGE_SCROLL_ROWS)
    }

    pub(super) fn scroll_to(&mut self, offset: usize) {
        self.stop_scroll();
        self.move_to(offset);
    }

    fn move_to(&mut self, offset: usize) {
        self.pending_scroll_from_end = None;
        self.scroll_anchor = None;
        self.scroll_offset = offset;
        self.selected = None;
        self.auto_follow = false;
    }

    pub(super) fn toggle_selected_expansion(&mut self) {
        let Some(index) = self.selected else {
            return;
        };
        if work_anchor(index).is_some() {
            self.auto_follow = false;
            self.toggle_expansion(index);
            return;
        }
        if let Some(detail) = self.detail_for_index(index) {
            self.requested_detail = Some(detail);
            return;
        }
        if self.item_can_expand(index) {
            self.toggle_expansion(index);
        }
    }

    pub(super) fn toggle_expansion(&mut self, index: usize) {
        if let Some(key) = self.fold_key_for_index(index) {
            self.fold_state.toggle(key);
            self.invalidate_terminal_cache();
        }
    }

    pub(super) fn fold_key_for_index(&self, index: usize) -> Option<String> {
        if let Some(anchor) = work_anchor(index) {
            return self
                .fold_key_for_index(anchor)
                .map(|key| format!("work:{key}"));
        }
        match self.items.get(index)? {
            TimelineItem {
                kind: TimelineItemKind::Tool(tool),
            } => Some(tool.tool_id.clone()),
            TimelineItem {
                kind: TimelineItemKind::SubagentTrace(trace),
            } => Some(trace.trace_id().to_string()),
            TimelineItem {
                kind: TimelineItemKind::PlanReview(review),
            } => Some(review.review_id().to_string()),
            TimelineItem {
                kind:
                    TimelineItemKind::User(..)
                    | TimelineItemKind::Assistant(_)
                    | TimelineItemKind::TerminalNotice(_)
                    | TimelineItemKind::System(_)
                    | TimelineItemKind::Compaction { .. }
                    | TimelineItemKind::Error(_)
                    | TimelineItemKind::Shell(_)
                    | TimelineItemKind::ShellOutput(_),
            } => Some(format!("message-{index}")),
            _ => None,
        }
    }

    pub(super) fn item_can_expand(&self, index: usize) -> bool {
        if index == TOOL_OVERFLOW_INDEX {
            return !self.show_all_tools && self.hidden_tool_count() > 0;
        }
        match self.items.get(index) {
            Some(TimelineItem {
                kind: TimelineItemKind::Tool(tool),
            }) => tool.can_expand(),
            Some(TimelineItem {
                kind: TimelineItemKind::SubagentTrace(trace),
            }) => trace.has_items(),
            Some(TimelineItem {
                kind: TimelineItemKind::PlanReview(review),
            }) => review.can_expand(),
            Some(item) => self.settings.message_folding && item_is_foldable_message(item),
            None => false,
        }
    }

    pub(super) fn open_context_menu(&mut self, index: usize, column: u16, row: u16) -> bool {
        let Some(item) = self.items.get(index) else {
            return false;
        };
        if item.transcript_text().is_none() {
            return false;
        }
        let viewport = self
            .last_area
            .unwrap_or_else(|| Rect::new(0, 0, u16::MAX, self.last_viewport_height.max(1)));
        self.context_menu = Some(TranscriptContextMenu::at_message(
            format!("transcript-message-{index}"),
            (column, row),
            viewport,
            self.item_can_expand(index),
            true,
        ));
        true
    }

    pub(super) fn detail_for_index(&self, index: usize) -> Option<ToolDetail> {
        match self.items.get(index)? {
            TimelineItem {
                kind: TimelineItemKind::Tool(tool),
            } => tool.detail(),
            TimelineItem {
                kind: TimelineItemKind::Shell(command),
            } => Some(ToolDetail {
                tool_id: None,
                title: "Shell".to_string(),
                command: Some(command.clone()),
                arguments: String::new(),
                output: self.shell_output_after(index),
                failed: false,
                running: false,
            }),
            TimelineItem {
                kind: TimelineItemKind::Error(text),
            } => Some(ToolDetail {
                tool_id: None,
                title: "Error".to_string(),
                command: None,
                arguments: String::new(),
                output: Some(text.clone()),
                failed: true,
                running: false,
            }),
            _ => None,
        }
    }

    pub(super) fn shell_output_after(&self, index: usize) -> Option<String> {
        self.items
            .iter()
            .skip(index + 1)
            .find_map(|item| match &item.kind {
                TimelineItemKind::ShellOutput(output) if !output.trim().is_empty() => {
                    Some(output.clone())
                }
                _ => None,
            })
    }
}

pub(super) fn item_is_non_message_selectable(item: &TimelineItem) -> bool {
    matches!(
        item.kind,
        TimelineItemKind::Tool(_)
            | TimelineItemKind::Shell(_)
            | TimelineItemKind::SubagentTrace(_)
            | TimelineItemKind::PlanReview(_)
            | TimelineItemKind::Error(_)
    )
}

pub(super) fn item_is_foldable_message(item: &TimelineItem) -> bool {
    item.transcript_text()
        .is_some_and(|text| text.lines().count() > MESSAGE_FOLD_LINE_LIMIT)
}
