use super::*;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(in crate::app) struct ContextWindowCounter {
    pub(in crate::app) used_tokens: u64,
    pub(in crate::app) max_tokens: u64,
    pub(in crate::app) hovered: bool,
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub(in crate::app) struct ContextWindowBreakdown {
    pub(in crate::app) active_context_turn: Option<u64>,
    pub(in crate::app) system_tokens: u64,
    pub(in crate::app) skills_tokens: u64,
    pub(in crate::app) retrieved_tokens: u64,
    pub(in crate::app) other_context_tokens: u64,
    pub(in crate::app) context_total_tokens: u64,
    pub(in crate::app) prompt_tokens: u64,
    pub(in crate::app) cached_prompt_tokens: u64,
    pub(in crate::app) output_tokens: u64,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(in crate::app) enum ContextBreakdownCategory {
    System,
    Skills,
    Retrieved,
    OtherContext,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(in crate::app) struct ContextBreakdownSegment {
    pub(in crate::app) label: &'static str,
    pub(in crate::app) tokens: u64,
    pub(in crate::app) color: Color,
}

impl ContextWindowBreakdown {
    pub(in crate::app) fn begin_turn(&mut self) {
        self.prompt_tokens = 0;
        self.cached_prompt_tokens = 0;
        self.output_tokens = 0;
    }

    pub(in crate::app) fn start_context_turn(&mut self, turn_id: String) {
        self.active_context_turn = Some(stable_context_turn_key(&turn_id));
        self.system_tokens = 0;
        self.skills_tokens = 0;
        self.retrieved_tokens = 0;
        self.other_context_tokens = 0;
        self.context_total_tokens = 0;
    }

    pub(in crate::app) fn record_context_block(
        &mut self,
        block: &roder_api::events::ContextBlockAdded,
    ) {
        let key = stable_context_turn_key(&block.turn_id);
        if self.active_context_turn != Some(key) {
            self.start_context_turn(block.turn_id.clone());
        }
        let tokens = u64::from(block.estimated_tokens);
        match context_block_category(&block.block_type) {
            ContextBreakdownCategory::System => {
                self.system_tokens = self.system_tokens.saturating_add(tokens)
            }
            ContextBreakdownCategory::Skills => {
                self.skills_tokens = self.skills_tokens.saturating_add(tokens)
            }
            ContextBreakdownCategory::Retrieved => {
                self.retrieved_tokens = self.retrieved_tokens.saturating_add(tokens)
            }
            ContextBreakdownCategory::OtherContext => {
                self.other_context_tokens = self.other_context_tokens.saturating_add(tokens)
            }
        }
        self.context_total_tokens = self.context_total_tokens.saturating_add(tokens);
    }

    pub(in crate::app) fn record_context_completed(
        &mut self,
        completed: &roder_api::events::ContextAssemblyCompleted,
    ) {
        let key = stable_context_turn_key(&completed.turn_id);
        if self.active_context_turn != Some(key) {
            self.start_context_turn(completed.turn_id.clone());
        }
        self.context_total_tokens = u64::from(completed.estimated_tokens);
    }

    pub(in crate::app) fn record_skill_index(
        &mut self,
        rendered: &roder_api::skills::SkillIndexRendered,
    ) {
        let key = stable_context_turn_key(&rendered.turn_id);
        if self.active_context_turn != Some(key) {
            self.start_context_turn(rendered.turn_id.clone());
        }
        let tokens = u64::from(rendered.estimated_tokens);
        self.skills_tokens = self.skills_tokens.saturating_add(tokens);
        self.context_total_tokens = self.context_total_tokens.saturating_add(tokens);
    }

    pub(in crate::app) fn record_usage(&mut self, usage: &TokenUsage) {
        // Usage carrying `context_tokens` aggregates several model requests;
        // its prompt count is not one prompt. Providers that report it also
        // report each request, which is what the breakdown sizes from.
        if usage.context_tokens.is_some() {
            return;
        }
        self.prompt_tokens = self.prompt_tokens.max(u64::from(usage.prompt_tokens));
        self.cached_prompt_tokens = self
            .cached_prompt_tokens
            .max(u64::from(usage.cached_prompt_tokens));
        self.output_tokens = self.output_tokens.max(u64::from(usage.completion_tokens));
    }

    pub(in crate::app) fn conversation_tokens(self, counter: ContextWindowCounter) -> u64 {
        let context = self.context_total_tokens.max(
            self.system_tokens
                .saturating_add(self.skills_tokens)
                .saturating_add(self.retrieved_tokens)
                .saturating_add(self.other_context_tokens),
        );
        let used_without_output = counter.used_tokens.saturating_sub(self.output_tokens);
        let prompt = if self.prompt_tokens > 0 {
            self.prompt_tokens
        } else {
            used_without_output
        };
        prompt.saturating_sub(context)
    }

    pub(in crate::app) fn segments(
        self,
        counter: ContextWindowCounter,
        theme: Theme,
    ) -> Vec<ContextBreakdownSegment> {
        let mut segments = Vec::new();
        push_context_segment(
            &mut segments,
            "System / context",
            self.system_tokens,
            theme.subtle,
        );
        push_context_segment(
            &mut segments,
            "Skills",
            self.skills_tokens,
            theme.accent_soft,
        );
        push_context_segment(
            &mut segments,
            "Retrieved context",
            self.retrieved_tokens,
            theme.tool,
        );
        push_context_segment(
            &mut segments,
            "Other context",
            self.other_context_tokens,
            theme.commentary,
        );
        push_context_segment(
            &mut segments,
            "Conversation",
            self.conversation_tokens(counter),
            theme.diff_removed,
        );
        push_context_segment(
            &mut segments,
            "Output",
            self.output_tokens,
            theme.diff_added,
        );
        if segments.is_empty() && counter.used_tokens > 0 {
            push_context_segment(
                &mut segments,
                "Conversation",
                counter.used_tokens,
                theme.diff_removed,
            );
        }
        segments
    }
}

pub(in crate::app) fn push_context_segment(
    segments: &mut Vec<ContextBreakdownSegment>,
    label: &'static str,
    tokens: u64,
    color: Color,
) {
    if tokens > 0 {
        segments.push(ContextBreakdownSegment {
            label,
            tokens,
            color,
        });
    }
}

pub(in crate::app) fn context_block_category(block_type: &str) -> ContextBreakdownCategory {
    match block_type {
        "Instruction" | "SafetyPolicy" | "TaskMetadata" | "PriorSummary" | "EntrypointHint" => {
            ContextBreakdownCategory::System
        }
        "Memory" | "RepositoryFact" | "RetrievedDocument" | "RetrievalHint" => {
            ContextBreakdownCategory::Retrieved
        }
        other if other.to_ascii_lowercase().contains("skill") => ContextBreakdownCategory::Skills,
        _ => ContextBreakdownCategory::OtherContext,
    }
}

pub(in crate::app) fn stable_context_turn_key(turn_id: &str) -> u64 {
    turn_id.bytes().fold(0xcbf29ce484222325, |hash, byte| {
        hash.wrapping_mul(0x100000001b3) ^ u64::from(byte)
    })
}

pub(in crate::app) fn render_context_window_popup(
    f: &mut Frame<'_>,
    area: Rect,
    counter: ContextWindowCounter,
    breakdown: ContextWindowBreakdown,
    theme: Theme,
) {
    let Some(popup_area) = context_window_popup_area(area) else {
        return;
    };
    let segments = breakdown.segments(counter, theme);
    let borders = if theme.borders_visible {
        Borders::ALL
    } else {
        Borders::NONE
    };
    let block = Block::default()
        .borders(borders)
        .border_type(theme.border_type)
        .style(theme.dialog_surface())
        .border_style(theme.dialog())
        .title(Span::styled(" Context ", theme.accent()));
    let inner = block.inner(popup_area);
    f.render_widget(Clear, popup_area);
    f.render_widget(block, popup_area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let mut lines = Vec::new();
    let percent_label = format!("{:.0}% Full", counter.percent().min(999.0));
    let token_label = format!(
        "{} / {} tokens",
        compact_token_count(counter.used_tokens),
        compact_token_count(counter.max_tokens)
    );
    lines.push(Line::from(vec![
        Span::styled(percent_label.clone(), theme.strong()),
        Span::styled(
            right_pad_for_popup(&percent_label, &token_label, inner.width),
            theme.text(),
        ),
        Span::styled(token_label, theme.muted()),
    ]));
    lines.push(context_usage_bar_line(
        &segments,
        counter,
        inner.width,
        theme,
    ));
    lines.push(Line::from(""));
    for segment in &segments {
        lines.push(context_popup_row(
            segment.label,
            segment.tokens,
            segment.color,
            inner.width,
            theme,
        ));
    }
    if breakdown.cached_prompt_tokens > 0 {
        lines.push(context_popup_row(
            "Cached input",
            breakdown.cached_prompt_tokens,
            theme.subtle,
            inner.width,
            theme,
        ));
    }
    let free_tokens = counter.max_tokens.saturating_sub(counter.used_tokens);
    lines.push(context_popup_row(
        "Available",
        free_tokens,
        theme.muted,
        inner.width,
        theme,
    ));

    f.render_widget(
        Paragraph::new(Text::from(lines))
            .style(theme.dialog_surface())
            .alignment(Alignment::Left),
        inner,
    );
}

pub(in crate::app) fn context_window_popup_area(area: Rect) -> Option<Rect> {
    if area.width < 24 || area.height < 6 {
        return None;
    }
    let width = area.width.clamp(24, 54);
    let height = area.height.clamp(6, 14);
    Some(Rect::new(
        area.x + area.width.saturating_sub(width),
        area.y,
        width,
        height,
    ))
}

pub(in crate::app) fn context_usage_bar_line(
    segments: &[ContextBreakdownSegment],
    counter: ContextWindowCounter,
    width: u16,
    theme: Theme,
) -> Line<'static> {
    let bar_width = usize::from(width).saturating_sub(2).max(1);
    let filled = (counter
        .used_tokens
        .saturating_mul(bar_width as u64)
        .checked_div(counter.max_tokens)
        .unwrap_or(0) as usize)
        .min(bar_width);
    let mut spans = Vec::new();
    let mut used_cells = 0usize;
    let segment_total = segments
        .iter()
        .map(|segment| segment.tokens)
        .sum::<u64>()
        .max(1);
    for (index, segment) in segments.iter().enumerate() {
        let mut cells = ((segment.tokens.saturating_mul(filled as u64)) / segment_total) as usize;
        if segment.tokens > 0 && cells == 0 && used_cells < filled {
            cells = 1;
        }
        if index + 1 == segments.len() {
            cells = filled.saturating_sub(used_cells);
        }
        cells = cells.min(filled.saturating_sub(used_cells));
        if cells > 0 {
            spans.push(Span::styled(
                "─".repeat(cells),
                Style::default().fg(segment.color),
            ));
            used_cells += cells;
        }
    }
    if used_cells < filled {
        spans.push(Span::styled(
            "─".repeat(filled - used_cells),
            Style::default().fg(theme.diff_removed),
        ));
    }
    if filled < bar_width {
        spans.push(Span::styled("─".repeat(bar_width - filled), theme.muted()));
    }
    Line::from(spans)
}

pub(in crate::app) fn context_popup_row(
    label: &'static str,
    tokens: u64,
    color: Color,
    width: u16,
    theme: Theme,
) -> Line<'static> {
    let value = compact_token_count(tokens);
    Line::from(vec![
        Span::styled("■ ", Style::default().fg(color)),
        Span::styled(label.to_string(), theme.text()),
        Span::styled(
            right_pad_for_popup(label, &value, width.saturating_sub(2)),
            theme.text(),
        ),
        Span::styled(value, theme.muted()),
    ])
}

pub(in crate::app) fn right_pad_for_popup(left: &str, right: &str, width: u16) -> String {
    let left_width = left.chars().count();
    let right_width = right.chars().count();
    let width = usize::from(width);
    " ".repeat(width.saturating_sub(left_width + right_width).max(1))
}

impl ContextWindowCounter {
    pub(in crate::app) fn label(self) -> String {
        if self.hovered {
            return self.expanded_label();
        }
        format!("│ {:.2}% │", self.percent())
    }

    pub(in crate::app) fn spans(self, theme: Theme) -> Vec<Span<'static>> {
        if self.hovered {
            return vec![Span::styled(self.label(), theme.muted())];
        }
        let cells = 5usize;
        let filled = if self.used_tokens == 0 {
            0
        } else {
            (((self.percent() / 100.0) * cells as f64).ceil() as usize).clamp(1, cells)
        };
        vec![
            Span::styled("│ ", theme.muted()),
            Span::styled("▰".repeat(filled), theme.subtle()),
            Span::styled("▱".repeat(cells.saturating_sub(filled)), theme.muted()),
            Span::styled(format!(" {:.2}% │", self.percent()), theme.muted()),
        ]
    }

    pub(in crate::app) fn percent(self) -> f64 {
        if self.max_tokens == 0 {
            return 0.0;
        }
        (self.used_tokens as f64 / self.max_tokens as f64) * 100.0
    }

    pub(in crate::app) fn expanded_label(self) -> String {
        format!(
            "│ {} / {} │",
            compact_token_count(self.used_tokens),
            compact_token_count(self.max_tokens)
        )
    }

    pub(in crate::app) fn hit_test(self, width: u16, row: u16, column: u16) -> bool {
        row == 0 && column >= width.saturating_sub(self.expanded_label().chars().count() as u16)
    }
}

pub(in crate::app) fn compact_token_count(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        let floored_tenths = tokens / 100_000;
        return format!("{}.{}M", floored_tenths / 10, floored_tenths % 10);
    }
    if tokens >= 1_000 {
        return format!("{}K", tokens / 1_000);
    }
    tokens.to_string()
}

pub(in crate::app) fn context_window_for_provider_model(
    provider: &str,
    model: &str,
) -> Option<u32> {
    lookup_provider_model(provider, model)
        .and_then(|entry| (entry.context_window > 0).then_some(entry.context_window))
}

pub(in crate::app) fn context_window_from_options(
    options: &[ProviderOption],
    provider: &str,
    model: &str,
) -> Option<u32> {
    options
        .iter()
        .find(|option| option.provider_id == provider && option.model_id == model)
        .and_then(|option| option.context_window)
}

pub(in crate::app) fn record_usage_counters(
    current_turn_input_tokens: &mut u32,
    current_turn_output_tokens: &mut u32,
    current_turn_total_tokens: &mut u32,
    thread_tokens: &mut u64,
    context_window_tokens: &mut u64,
    usage: TokenUsage,
) {
    let total_tokens = usage
        .total_tokens
        .max(usage.prompt_tokens.saturating_add(usage.completion_tokens));

    *current_turn_input_tokens = (*current_turn_input_tokens).max(usage.prompt_tokens);
    *current_turn_output_tokens = (*current_turn_output_tokens).max(usage.completion_tokens);
    if total_tokens > *current_turn_total_tokens {
        let delta = total_tokens - *current_turn_total_tokens;
        *thread_tokens = thread_tokens.saturating_add(u64::from(delta));
        *current_turn_total_tokens = total_tokens;
    }
    let context_tokens = usage.context_window_tokens();
    if context_tokens > 0 {
        *context_window_tokens = u64::from(context_tokens);
    }
}
