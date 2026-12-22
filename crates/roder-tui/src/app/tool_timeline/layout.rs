use ratatui::{
    text::Span,
    widgets::{Paragraph, Wrap},
};

use super::*;

/// Anchor the viewport to a real item, not to transient group headers.
#[derive(Debug, Clone, Copy)]
pub(super) struct ScrollAnchor {
    pub(super) item: usize,
    pub(super) offset: isize,
}

/// Lines being rebuilt. A streaming reply changes only at its end, so most of them come back
/// unchanged and need not be measured again.
#[derive(Debug, Clone)]
pub(super) struct ReplacedLines {
    start: usize,
    lines: Vec<Line<'static>>,
    heights: Vec<usize>,
}

impl ReplacedLines {
    fn height(&self, index: usize, line: &Line<'_>) -> Option<usize> {
        let index = index.checked_sub(self.start)?;
        (self.lines.get(index)? == line).then(|| self.heights[index])
    }
}

impl TimelineRenderCache {
    pub(super) fn message_rows(&self, item: usize) -> Option<MessageRows<'_>> {
        let CachedTimelineItem {
            line_start,
            last_row,
            ..
        } = *self.items.get(item)?;
        let last_row = last_row?;
        let end = self.line_ends.partition_point(|end| *end <= last_row + 1);
        Some(MessageRows {
            lines: &self.lines[line_start..end],
            line_ends: &self.line_ends[line_start..end],
            first_row: line_start
                .checked_sub(1)
                .map_or(0, |previous| self.line_ends[previous]),
        })
    }

    fn item_rows(&self, index: usize) -> Option<(usize, usize)> {
        let last = self.items.get(index)?.last_row?;
        let end = self.row_items.partition_point(|(row, _)| *row <= last);
        let start = self.row_items[..end].partition_point(|(_, item)| *item != index);
        Some((self.row_items.get(start)?.0, last))
    }

    fn anchor_at(&self, scroll: usize) -> Option<ScrollAnchor> {
        let start = self.row_items.partition_point(|(row, _)| *row < scroll);
        let (_, item) = self.row_items[start..]
            .iter()
            .find(|(_, item)| *item < self.items.len())?;
        let (first, _) = self.item_rows(*item)?;
        Some(ScrollAnchor {
            item: *item,
            offset: scroll as isize - first as isize,
        })
    }
}

impl TimelineState {
    #[cfg(test)]
    pub fn render(&mut self, theme: Theme, area: Rect) -> TimelineRender {
        self.render_with_frame(theme, area, 0)
    }

    pub fn render_with_frame(
        &mut self,
        theme: Theme,
        area: Rect,
        animation_frame: u64,
    ) -> TimelineRender {
        let (mut render, links) = self.render_with_links(theme, area, animation_frame);
        links.strip_tags(&mut render.text);
        render
    }

    pub fn render_with_links(
        &mut self,
        theme: Theme,
        area: Rect,
        animation_frame: u64,
    ) -> (TimelineRender, Arc<LinkTargets>) {
        self.prepare_render_cache(theme, area.width, animation_frame);
        self.sync_stream_effects();
        self.last_viewport_height = area.height;
        self.last_area = Some(area);
        let cached_render = self
            .render_cache
            .as_ref()
            .expect("render cache is populated before rendering");
        let max_scroll = max_scroll(cached_render.visual_height, area.height);
        self.last_visual_height = cached_render.visual_height;
        if let Some(distance) = self.pending_scroll_from_end.take() {
            self.scroll_offset = cached_render.visual_height.saturating_sub(distance);
        }
        if !self.auto_follow
            && let Some(anchor) = self.scroll_anchor
            && let Some((first, last)) = cached_render.item_rows(anchor.item)
        {
            self.scroll_offset = first.saturating_add_signed(anchor.offset).min(last);
        }
        if !self.auto_follow && self.scroll_anchor.is_none() && self.scroll_offset == max_scroll {
            self.auto_follow = true;
        }
        // Auto-follow retains the normal three-row margin. Explicit scrolling
        // may place the last message halfway up the viewport.
        let limit = if self.auto_follow || self.selected.is_some() {
            max_scroll
        } else {
            max_scroll.max(
                cached_render
                    .visual_height
                    .saturating_sub(BOTTOM_PADDING_ROWS + usize::from(area.height).div_ceil(2)),
            )
        };
        let scroll = scroll_for_state(
            self.focus,
            self.selected,
            self.auto_follow,
            self.scroll_offset,
            area.height,
            &cached_render.row_items,
            limit,
        );
        if area.height > 0 {
            self.scroll_anchor = cached_render.anchor_at(scroll);
        }
        self.hit_rows = visible_hit_rows(area, scroll, area.height, &cached_render.row_items);
        self.scroll_offset = scroll;
        let window = render_window_lines(
            &cached_render.lines,
            &cached_render.line_ends,
            scroll,
            usize::from(area.height),
            TIMELINE_OVERSCAN_ROWS,
        );
        (
            TimelineRender {
                text: Text::from(window.lines),
                scroll,
                text_scroll: window.text_scroll,
            },
            cached_render.link_targets.clone(),
        )
    }

    /// Match text revealed since the last render to its lines in the new layout.
    fn sync_stream_effects(&mut self) {
        let Some(cache) = &self.render_cache else {
            return;
        };
        for item in self.stream_effects.take_revealed() {
            let animator = self
                .items
                .get_mut(item)
                .and_then(TimelineItem::animator_mut);
            if let (Some(animator), Some(rows)) = (animator, cache.message_rows(item)) {
                self.stream_effects
                    .sync(item, animator.take_revealed(), rows.lines);
            }
        }
    }

    pub(super) fn prepare_render_cache(&mut self, theme: Theme, width: u16, animation_frame: u64) {
        let key = self.render_cache_key(theme, width);
        let dirty = self.render_dirty_from.take();
        if let Some(mut cache) = self.render_cache.take()
            && cache.key == key
            && cache.items.len() == self.items.len()
        {
            // A reasoning item's visibility can affect separators before it
            // and hide an older reasoning item. Rebuild if that changes.
            let visibility_changed = dirty.is_some_and(|from| {
                !theme.hide_thinking
                    && self.items[from..].iter().enumerate().any(|(offset, item)| {
                        let TimelineItemKind::Reasoning(message) = &item.kind else {
                            return false;
                        };
                        let index = Some(from + offset);
                        if index < cache.latest_reasoning {
                            return false;
                        }
                        let visible_before = index == cache.latest_reasoning;
                        let visible_now = !reasoning_visible_body(&message.text).trim().is_empty();
                        visible_before != visible_now
                    })
            });
            if !visibility_changed {
                let running = cache
                    .first_running_tool
                    .filter(|_| animation_frame != cache.animation_frame);
                if let Some(start) = dirty.into_iter().chain(running).min() {
                    cache.animation_frame = animation_frame;
                    let mut link_targets = std::mem::take(&mut cache.link_targets);
                    let link_targets_mut = Arc::make_mut(&mut link_targets);
                    cache.truncate_at(start, link_targets_mut);
                    self.build_lines(start, &mut cache, link_targets_mut);
                    cache.replaced = None;
                    cache.link_targets = link_targets;
                }
                self.render_cache = Some(cache);
                return;
            }
        }

        let mut link_targets = LinkTargets::default();
        let mut cache = TimelineRenderCache {
            key,
            lines: Vec::new(),
            line_ends: Vec::new(),
            replaced: None,
            row_items: Vec::new(),
            items: Vec::with_capacity(self.items.len()),
            visual_height: 0,
            tool_visibility: self.tool_visibility(),
            latest_reasoning: (!theme.hide_thinking)
                .then(|| self.latest_reasoning_index())
                .flatten(),
            first_running_tool: None,
            animation_frame,
            link_targets: Arc::default(),
            #[cfg(test)]
            rebuilt_from: 0,
        };
        self.build_lines(0, &mut cache, &mut link_targets);
        cache.link_targets = Arc::new(link_targets);
        self.render_cache = Some(cache);
    }

    pub(super) fn render_cache_key(&self, theme: Theme, width: u16) -> TimelineRenderCacheKey {
        TimelineRenderCacheKey {
            width,
            theme,
            selected: (self.focus == TimelineFocus::Timeline)
                .then_some(self.selected)
                .flatten(),
            show_all_tools: self.show_all_tools,
            message_folding: self.settings.message_folding,
        }
    }

    pub(super) fn scroll_for(
        &self,
        height: u16,
        row_items: &[(usize, usize)],
        max_scroll: usize,
    ) -> usize {
        scroll_for_state(
            self.focus,
            self.selected,
            self.auto_follow,
            self.scroll_offset,
            height,
            row_items,
            max_scroll,
        )
    }

    fn build_lines(
        &self,
        start: usize,
        cache: &mut TimelineRenderCache,
        link_targets: &mut LinkTargets,
    ) {
        #[cfg(test)]
        {
            cache.rebuilt_from = start;
        }
        let TimelineRenderCacheKey { theme, width, .. } = cache.key;
        let mut overflow_index = cache
            .tool_visibility
            .overflow_insertions
            .partition_point(|(index, _)| *index < start);
        let now = local_now();
        for (index, item) in self.items.iter().enumerate().skip(start) {
            cache.items.push(CachedTimelineItem {
                line_start: cache.lines.len(),
                link_start: link_targets.len(),
                last_row: None,
            });
            while let Some(&(at, count)) = cache
                .tool_visibility
                .overflow_insertions
                .get(overflow_index)
                && at == index
            {
                overflow_index += 1;
                render::push_tool_overflow_line(
                    count,
                    self.focus == TimelineFocus::Timeline
                        && self.selected == Some(TOOL_OVERFLOW_INDEX),
                    theme,
                    width,
                    &mut cache.lines,
                );
                cache.index_new_lines(Some(TOOL_OVERFLOW_INDEX));
            }
            if let Some(work) = cache.tool_visibility.summaries.get(&index) {
                let row = work_row(index);
                cache.lines.push(render::work_line(
                    work,
                    self.focus == TimelineFocus::Timeline && self.selected == Some(row),
                    theme,
                    width,
                ));
                cache.index_new_lines(Some(row));
            }
            if matches!(item.kind, TimelineItemKind::Tool(_))
                && cache.tool_visibility.visible.binary_search(&index).is_err()
            {
                continue;
            }
            // Honor `display: none` for `.timeline-thinking`. This is the
            // headline RFC demo — themes like minimal.css hide the model's
            // chain-of-thought.
            if !item_is_visible(item, index, cache.latest_reasoning, theme.hide_thinking) {
                continue;
            }
            if cache.first_running_tool.is_none()
                && matches!(&item.kind, TimelineItemKind::Tool(tool)
                    if tool.status == ToolTimelineStatus::Running)
            {
                cache.first_running_tool = Some(index);
            }
            let selected = self.focus == TimelineFocus::Timeline
                && self.selected == Some(index)
                && self.item_is_selectable(item);
            let expanded = self
                .fold_key_for_index(index)
                .is_some_and(|key| self.fold_state.is_expanded(&key));
            item.render(
                selected,
                expanded,
                theme,
                width,
                cache.animation_frame,
                self.settings.message_folding,
                now,
                &mut cache.lines,
                link_targets,
            );
            self.image_previews
                .append_rows(index, theme, width, &mut cache.lines);
            let row_start = cache.visual_height;
            cache.index_new_lines(Some(index));
            if cache.visual_height > row_start {
                cache.items[index].last_row = Some(cache.visual_height - 1);
            }
            if self.should_separate_visible_item(
                index,
                &cache.tool_visibility.visible,
                cache.latest_reasoning,
                theme.hide_thinking,
            ) {
                cache.lines.push(Line::raw(""));
                cache.index_new_lines(None);
            }
        }
        for _ in 0..BOTTOM_PADDING_ROWS {
            cache.lines.push(Line::raw(""));
        }
        cache.index_new_lines(None);
    }

    pub(super) fn tool_visibility(&self) -> ToolVisibility {
        let mut visibility = ToolVisibility::default();
        let mut start = 0;
        for (index, item) in self.items.iter().enumerate() {
            let elapsed = match &item.kind {
                TimelineItemKind::User(..) => {
                    self.live_tools(start..index, &mut visibility);
                    start = index + 1;
                    continue;
                }
                TimelineItemKind::TurnCompleted(turn) => {
                    Some(turn.wall_elapsed.unwrap_or(turn.elapsed))
                }
                TimelineItemKind::Assistant(AssistantMessage {
                    completed_reply: Some(reply),
                    ..
                }) => reply.elapsed,
                _ => continue,
            };
            self.completed_tools(start..index, elapsed, &mut visibility);
            start = index + 1;
        }
        self.live_tools(start..self.items.len(), &mut visibility);
        visibility
    }

    /// Folding a finished turn's tools must not take away the image or video the user
    /// asked for.
    fn shows_media_output(&self, index: usize) -> bool {
        matches!(&self.items[index].kind, TimelineItemKind::Tool(tool)
            if tool.status == ToolTimelineStatus::Completed
                && (is_media_output_tool(&tool.entry.name)
                    || self.image_previews.has_video(index)))
            && self.image_previews.has(index)
    }

    fn live_tools(&self, range: std::ops::Range<usize>, visibility: &mut ToolVisibility) {
        let mut group = Vec::new();
        for index in range {
            match &self.items[index].kind {
                TimelineItemKind::Tool(tool)
                    if self.show_all_tools
                        || tool.status == ToolTimelineStatus::Failed
                        || self.shows_media_output(index) =>
                {
                    push_collapsed_tool_group(visibility, &group);
                    group.clear();
                    visibility.visible.push(index);
                }
                TimelineItemKind::Tool(_) => group.push(index),
                TimelineItemKind::Assistant(_) => {
                    push_collapsed_tool_group(visibility, &group);
                    group.clear();
                }
                _ => {}
            }
        }
        push_collapsed_tool_group(visibility, &group);
    }

    fn completed_tools(
        &self,
        range: std::ops::Range<usize>,
        elapsed: Option<Duration>,
        visibility: &mut ToolVisibility,
    ) {
        let mut summary = WorkSummary {
            elapsed,
            ..Default::default()
        };
        let mut first = None;
        for index in range.clone() {
            let TimelineItemKind::Tool(tool) = &self.items[index].kind else {
                continue;
            };
            if tool.status != ToolTimelineStatus::Completed || self.shows_media_output(index) {
                continue;
            }
            first.get_or_insert(index);
            match tool.entry.name.as_str() {
                "apply_patch" | "edit" | "multi_edit" | "write_file" => summary.edits += 1,
                name if is_shell_like_tool(name) => summary.commands += 1,
                _ => summary.others += 1,
            }
        }
        // A single tool already fits on one row and has a more useful title.
        let mut expanded = true;
        if let Some(anchor) = first
            && summary.commands + summary.edits + summary.others > 1
        {
            expanded = self
                .fold_key_for_index(work_row(anchor))
                .is_some_and(|key| self.fold_state.is_expanded(&key));
            summary.expanded = expanded;
            visibility.summaries.insert(anchor, summary);
        }
        for index in range {
            if let TimelineItemKind::Tool(tool) = &self.items[index].kind
                && (expanded
                    || tool.status != ToolTimelineStatus::Completed
                    || self.shows_media_output(index))
            {
                visibility.visible.push(index);
            }
        }
    }

    pub(super) fn visible_tool_indices(&self) -> Vec<usize> {
        self.tool_visibility().visible
    }

    pub(super) fn hidden_tool_count(&self) -> usize {
        self.tool_visibility()
            .overflow_insertions
            .iter()
            .map(|(_, hidden_count)| hidden_count)
            .sum()
    }

    pub(super) fn latest_reasoning_index(&self) -> Option<usize> {
        self.items.iter().rposition(|item| {
            matches!(
                &item.kind,
                TimelineItemKind::Reasoning(message) if !reasoning_visible_body(&message.text).trim().is_empty()
            )
        })
    }

    pub(super) fn should_separate_visible_item(
        &self,
        index: usize,
        visible_tools: &[usize],
        latest_reasoning_index: Option<usize>,
        hide_thinking: bool,
    ) -> bool {
        let Some(next_index) =
            self.next_visible_index(index, visible_tools, latest_reasoning_index, hide_thinking)
        else {
            return false;
        };
        should_separate_items(&self.items[index], &self.items[next_index])
    }

    pub(super) fn next_visible_index(
        &self,
        index: usize,
        visible_tools: &[usize],
        latest_reasoning_index: Option<usize>,
        hide_thinking: bool,
    ) -> Option<usize> {
        self.items
            .iter()
            .enumerate()
            .skip(index + 1)
            .find_map(|(candidate, item)| {
                if matches!(item.kind, TimelineItemKind::Tool(_))
                    && visible_tools.binary_search(&candidate).is_err()
                {
                    return None;
                }
                if !item_is_visible(item, candidate, latest_reasoning_index, hide_thinking) {
                    return None;
                }
                Some(candidate)
            })
    }
}

pub(super) fn scroll_for_state(
    focus: TimelineFocus,
    selected: Option<usize>,
    auto_follow: bool,
    scroll_offset: usize,
    height: u16,
    row_items: &[(usize, usize)],
    max_scroll: usize,
) -> usize {
    if row_items.is_empty() || height == 0 {
        return 0;
    }
    if auto_follow {
        return max_scroll;
    }
    if focus == TimelineFocus::Timeline
        && let Some(selected) = selected
        && let Some((row, _)) = row_items.iter().find(|(_, index)| *index == selected)
    {
        let half = usize::from(height) / 2;
        return row.saturating_sub(half).min(max_scroll);
    }
    scroll_offset.min(max_scroll)
}

#[derive(Debug, Default, Clone, Eq, PartialEq)]
pub(super) struct ToolVisibility {
    pub(super) summaries: HashMap<usize, WorkSummary>,
    pub(super) visible: Vec<usize>,
    pub(super) overflow_insertions: Vec<(usize, usize)>,
}

#[derive(Debug, Default, Clone, Eq, PartialEq)]
pub(super) struct WorkSummary {
    pub elapsed: Option<Duration>,
    pub commands: usize,
    pub edits: usize,
    pub others: usize,
    pub expanded: bool,
}

pub(super) fn push_collapsed_tool_group(visibility: &mut ToolVisibility, group: &[usize]) {
    if group.len() <= TOOL_COLLAPSE_LIMIT {
        visibility.visible.extend_from_slice(group);
        return;
    }

    let visible_start = group.len() - TOOL_COLLAPSE_LIMIT;
    visibility
        .overflow_insertions
        .push((group[visible_start], visible_start));
    visibility
        .visible
        .extend_from_slice(&group[visible_start..]);
}

impl TimelineRenderCache {
    fn truncate_at(&mut self, item: usize, links: &mut LinkTargets) {
        let CachedTimelineItem {
            line_start: line,
            link_start: link,
            ..
        } = self.items[item];
        let lines = self.lines.split_off(line);
        let mut start = line.checked_sub(1).map_or(0, |last| self.line_ends[last]);
        let heights = self.line_ends.drain(line..).map(|end| {
            let height = end - start;
            start = end;
            height
        });
        self.replaced = Some(ReplacedLines {
            start: line,
            heights: heights.collect(),
            lines,
        });
        self.visual_height = self.line_ends.last().copied().unwrap_or(0);
        self.row_items.truncate(
            self.row_items
                .partition_point(|(row, _)| *row < self.visual_height),
        );
        self.items.truncate(item);
        links.truncate(link);
        if self
            .first_running_tool
            .is_some_and(|running| running >= item)
        {
            self.first_running_tool = None;
        }
    }

    fn index_new_lines(&mut self, item: Option<usize>) {
        for index in self.line_ends.len()..self.lines.len() {
            let line = &self.lines[index];
            let height = self
                .replaced
                .as_ref()
                .and_then(|replaced| replaced.height(index, line))
                .unwrap_or_else(|| line_visual_height(line, self.key.width));
            let end = self.visual_height + height;
            if let Some(item) = item {
                self.row_items
                    .extend((self.visual_height..end).map(|row| (row, item)));
            }
            self.line_ends.push(end);
            self.visual_height = end;
        }
    }
}

pub(super) struct RenderWindowLines {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) text_scroll: u16,
}

pub(super) fn render_window_lines(
    lines: &[Line<'static>],
    line_ends: &[usize],
    scroll: usize,
    height: usize,
    overscan_rows: usize,
) -> RenderWindowLines {
    if height == 0 || lines.is_empty() {
        return RenderWindowLines {
            lines: Vec::new(),
            text_scroll: 0,
        };
    }

    let render_top = scroll.saturating_sub(overscan_rows);
    let render_bottom = scroll.saturating_add(height).saturating_add(overscan_rows);
    let first = line_ends.partition_point(|end| *end <= render_top);
    let end = (line_ends.partition_point(|end| *end < render_bottom) + 1).min(lines.len());
    let first_line_start = first.checked_sub(1).map_or(0, |index| line_ends[index]);

    RenderWindowLines {
        lines: lines[first..end].to_vec(),
        text_scroll: scroll.saturating_sub(first_line_start).min(u16::MAX.into()) as u16,
    }
}

pub(super) fn line_visual_height(line: &Line<'_>, width: u16) -> usize {
    let width = width.max(1);
    if line.width() <= usize::from(width) {
        return 1;
    }
    // Words wrap as whole, so dividing by the width comes out too short.
    let spans = line
        .spans
        .iter()
        .map(|span| Span::styled(span.content.as_ref(), span.style));
    Paragraph::new(Line::from_iter(spans))
        .wrap(Wrap { trim: false })
        .line_count(width)
        .max(1)
}

pub(super) fn item_is_visible(
    item: &TimelineItem,
    index: usize,
    latest_reasoning_index: Option<usize>,
    hide_thinking: bool,
) -> bool {
    match item.kind {
        TimelineItemKind::Reasoning(_) => !hide_thinking && Some(index) == latest_reasoning_index,
        _ => true,
    }
}
