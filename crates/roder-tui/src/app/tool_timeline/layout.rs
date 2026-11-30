use super::*;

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
        self.last_viewport_height = area.height;
        self.last_area = Some(area);
        let cached_render = self
            .render_cache
            .as_ref()
            .expect("render cache is populated before rendering");
        let max_scroll = max_scroll(cached_render.visual_height, area.height);
        if !self.auto_follow && self.scroll_offset >= max_scroll {
            self.auto_follow = true;
        }
        let scroll = scroll_for_state(
            self.focus,
            self.selected,
            self.auto_follow,
            self.scroll_offset,
            area.height,
            &cached_render.row_items,
            max_scroll,
        );
        self.hit_rows = visible_hit_rows(area, scroll, area.height, &cached_render.row_items);
        self.scroll_offset = usize::from(scroll);
        let window = render_window_lines(
            &cached_render.lines,
            usize::from(scroll),
            usize::from(area.height),
            TIMELINE_OVERSCAN_ROWS,
            area.width,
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

    pub(super) fn prepare_render_cache(&mut self, theme: Theme, width: u16, animation_frame: u64) {
        let key = self.render_cache_key(theme, width);
        if !self.has_dynamic_render()
            && let Some(cache) = &self.render_cache
            && cache.key == key
        {
            return;
        }

        let mut link_targets = LinkTargets::default();
        let (lines, row_items, visual_height) =
            self.build_lines(theme, width, animation_frame, &mut link_targets);
        self.render_cache = Some(TimelineRenderCache {
            key,
            lines,
            row_items,
            visual_height,
            link_targets: Arc::new(link_targets),
        });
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
            fold_state_hash: fold_state_hash(&self.fold_state),
        }
    }

    pub(super) fn scroll_for(
        &self,
        height: u16,
        row_items: &[(usize, usize)],
        max_scroll: usize,
    ) -> u16 {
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

    pub(super) fn build_lines(
        &self,
        theme: Theme,
        width: u16,
        animation_frame: u64,
        link_targets: &mut LinkTargets,
    ) -> (Vec<Line<'static>>, Vec<(usize, usize)>, usize) {
        let mut lines = Vec::new();
        let mut row_items = Vec::new();
        let mut visual_row = 0;
        let tool_visibility = self.tool_visibility();
        let visible_tools = &tool_visibility.visible;
        let mut overflow_insertions = tool_visibility.overflow_insertions.iter().peekable();
        let latest_reasoning_index = self.latest_reasoning_index();
        let now = local_now();
        for (index, item) in self.items.iter().enumerate() {
            while let Some(overflow) = overflow_insertions.next_if(|overflow| overflow.0 == index) {
                let line_start = lines.len();
                render::push_tool_overflow_line(
                    overflow.1,
                    self.focus == TimelineFocus::Timeline
                        && self.selected == Some(TOOL_OVERFLOW_INDEX),
                    theme,
                    width,
                    &mut lines,
                );
                visual_row = map_rendered_lines(
                    &lines,
                    line_start,
                    visual_row,
                    width,
                    TOOL_OVERFLOW_INDEX,
                    &mut row_items,
                );
            }
            if matches!(item.kind, TimelineItemKind::Tool(_))
                && !self.show_all_tools
                && !visible_tools.contains(&index)
            {
                continue;
            }
            // Honor `display: none` for `.timeline-thinking`. This is the
            // headline RFC demo — themes like minimal.css hide the model's
            // chain-of-thought.
            if !item_is_visible(item, index, latest_reasoning_index, theme.hide_thinking) {
                continue;
            }
            let line_start = lines.len();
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
                animation_frame,
                self.settings.message_folding,
                now,
                &mut lines,
                link_targets,
            );
            self.image_previews
                .append_rows(index, theme, width, &mut lines);
            visual_row =
                map_rendered_lines(&lines, line_start, visual_row, width, index, &mut row_items);
            if self.should_separate_visible_item(
                index,
                visible_tools,
                latest_reasoning_index,
                theme.hide_thinking,
            ) {
                lines.push(Line::raw(""));
                visual_row += 1;
            }
        }
        for _ in 0..BOTTOM_PADDING_ROWS {
            lines.push(Line::raw(""));
            visual_row += 1;
        }
        (lines, row_items, visual_row)
    }

    pub(super) fn tool_visibility(&self) -> ToolVisibility {
        if self.show_all_tools {
            let visible = self
                .items
                .iter()
                .enumerate()
                .filter_map(|(index, item)| {
                    matches!(item.kind, TimelineItemKind::Tool(_)).then_some(index)
                })
                .collect();
            return ToolVisibility {
                visible,
                overflow_insertions: Vec::new(),
            };
        }

        let mut visibility = ToolVisibility::default();
        let mut group = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            if matches!(item.kind, TimelineItemKind::Assistant(_)) {
                push_collapsed_tool_group(&mut visibility, &group);
                group.clear();
            }
            if matches!(item.kind, TimelineItemKind::Tool(_)) {
                group.push(index);
            }
        }
        push_collapsed_tool_group(&mut visibility, &group);
        visibility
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
                    && !self.show_all_tools
                    && !visible_tools.contains(&candidate)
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
) -> u16 {
    if row_items.is_empty() || height == 0 {
        return 0;
    }
    if auto_follow {
        return max_scroll as u16;
    }
    if focus == TimelineFocus::Timeline
        && let Some(selected) = selected
        && let Some((row, _)) = row_items.iter().find(|(_, index)| *index == selected)
    {
        let half = usize::from(height) / 2;
        return row.saturating_sub(half).min(max_scroll) as u16;
    }
    scroll_offset.min(max_scroll) as u16
}

#[derive(Debug, Default, Clone, Eq, PartialEq)]
pub(super) struct ToolVisibility {
    pub(super) visible: Vec<usize>,
    pub(super) overflow_insertions: Vec<(usize, usize)>,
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

pub(super) fn fold_state_hash(fold_state: &TranscriptFoldState) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    fold_state.schema_version.hash(&mut hasher);
    for (key, expanded) in &fold_state.expanded {
        key.hash(&mut hasher);
        expanded.hash(&mut hasher);
    }
    hasher.finish()
}

pub(super) fn map_rendered_lines(
    lines: &[Line<'_>],
    line_start: usize,
    visual_row: usize,
    width: u16,
    index: usize,
    row_items: &mut Vec<(usize, usize)>,
) -> usize {
    let mut visual_row = visual_row;
    for line in &lines[line_start..] {
        let height = line_visual_height(line, width);
        for row in visual_row..visual_row + height {
            row_items.push((row, index));
        }
        visual_row += height;
    }
    visual_row
}

pub(super) struct RenderWindowLines {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) text_scroll: u16,
}

pub(super) fn render_window_lines(
    lines: &[Line<'static>],
    scroll: usize,
    height: usize,
    overscan_rows: usize,
    width: u16,
) -> RenderWindowLines {
    if height == 0 || lines.is_empty() {
        return RenderWindowLines {
            lines: Vec::new(),
            text_scroll: 0,
        };
    }

    let render_top = scroll.saturating_sub(overscan_rows);
    let render_bottom = scroll.saturating_add(height).saturating_add(overscan_rows);
    let mut visual_row = 0usize;
    let mut first_line_start = 0usize;
    let mut window = Vec::new();
    for line in lines {
        let line_start = visual_row;
        let line_height = line_visual_height(line, width);
        let line_end = line_start.saturating_add(line_height);
        visual_row = line_end;
        if line_end <= render_top {
            first_line_start = line_end;
            continue;
        }
        if line_start >= render_bottom {
            break;
        }
        window.push(line.clone());
    }

    RenderWindowLines {
        lines: window,
        text_scroll: scroll.saturating_sub(first_line_start) as u16,
    }
}

pub(super) fn line_visual_height(line: &Line<'_>, width: u16) -> usize {
    let width = usize::from(width).max(1);
    let line_width = line.width().max(1);
    line_width.div_ceil(width)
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
