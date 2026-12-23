use super::mouse_layer::{MenuList, MouseAction, MouseLayer};
use super::*;

pub(in crate::app) fn truncate(value: &str, max_chars: usize) -> String {
    let mut out = value.chars().take(max_chars).collect::<String>();
    if out.len() < value.len() {
        out.push_str("...");
    }
    out
}

const SPACES_256: &str = "                                                                                                                                                                                                                                                                ";

pub(in crate::app) fn line_with_gap(
    mut left: Vec<Span<'static>>,
    right: Vec<Span<'static>>,
    width: u16,
    gap_style: Style,
) -> Line<'static> {
    let left_width = spans_width(&left);
    let right_width = spans_width(&right);
    let gap = usize::from(width)
        .saturating_sub(left_width + right_width)
        .max(1);
    let gap_span = if gap <= SPACES_256.len() {
        Span::styled(&SPACES_256[..gap], gap_style)
    } else {
        Span::styled(" ".repeat(gap), gap_style)
    };
    left.push(gap_span);
    left.extend(right);
    Line::from(left)
}

pub(in crate::app) fn top_layout_constraints() -> [Constraint; 2] {
    [Constraint::Length(1), Constraint::Min(5)]
}

pub(in crate::app) fn spans_width(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|span| span.content.chars().count()).sum()
}

pub(in crate::app) fn centered_rect(area: Rect, width: u16, height: u16) -> Rect {
    Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width.min(area.width),
        height.min(area.height),
    )
}

/// Completion menus have a heading above their rows.
fn completion_rows(mouse: &mut MouseLayer, area: Rect, list: MenuList, len: usize) {
    let rows = Rect {
        y: area.y.saturating_add(1),
        height: area.height.saturating_sub(1),
        ..area
    };
    mouse.list(rows, list, 0, len, |_| 1);
}

pub(in crate::app) fn short_id(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) fn render(&mut self, f: &mut Frame<'_>) {
        // Moved out so renderers can borrow the app and register mouse targets together.
        let mut mouse = std::mem::take(&mut self.mouse);
        mouse.begin_frame();
        self.render_frame(f, &mut mouse);
        mouse.end_frame(f.buffer_mut(), self.theme);
        self.mouse = mouse;
    }

    fn render_frame(&mut self, f: &mut Frame<'_>, mouse: &mut MouseLayer) {
        self.transcript_links.clear();
        let area = f.area();
        self.last_frame_size = area.as_size();
        if let Some(bg) = self.theme.body_background {
            // Theme opted out of transparency — paint the whole frame so
            // subsequent widgets (which mostly use Style::default()) sit on
            // the themed surface instead of the terminal's native background.
            f.render_widget(Block::default().style(Style::default().bg(bg)), area);
        }
        if let Some(roadmap) = self.roadmap_mode.as_ref() {
            let activity = self
                .timeline
                .render_with_frame(self.theme, area, self.animation_frame)
                .text;
            render_roadmap_workspace(
                f,
                area,
                roadmap,
                self.theme,
                RoadmapWorkspaceMeta {
                    model: self.model.clone(),
                    status: if self.active_turn_id.is_some() {
                        working_status_label(self.compaction_active).to_string()
                    } else {
                        "roadmap ready".to_string()
                    },
                    active_turn: self.active_turn_id.is_some(),
                    spinner: spinner_frame(self.working_spinner, self.animation_frame)
                        .trim()
                        .to_string(),
                },
                activity,
                mouse,
            );
            self.render_overlays(f, area, mouse);
            return;
        }
        let active_agent_mode = self.active_agent_mode_label();
        let composer_hints = self.composer_info_hints();
        let model_name = self
            .model_options
            .iter()
            .find(|option| {
                option.provider_id == self.provider
                    && option.model_id == self.model
                    && !option.model_name.trim().is_empty()
                    && option.model_name != option.model_id
            })
            .map(|option| option.model_name.as_str())
            .or_else(|| {
                roder_api::lookup_provider_model(&self.provider, &self.model)
                    .map(|model| model.display_name)
            })
            .unwrap_or(&self.model);
        let mut model_label = model_name.to_owned();
        let mut effort = self.reasoning_effort.trim().chars();
        if let Some(first) = effort.next() {
            model_label.push_str(" — ");
            model_label.extend(first.to_uppercase());
            model_label.push_str(effort.as_str());
        }
        let mode = composer_mode(&self.composer);
        apply_composer_style(
            &mut self.composer,
            ComposerChrome {
                theme: self.theme,
                mode,
                policy_mode: self.policy_mode,
                agent_mode: active_agent_mode,
                model: &model_label,
            },
        );
        let event_height = event_log_height(self.show_event_log, self.events.len());
        let attachment_height = image_attachment_height(self.image_attachments.len());
        let queue_height = queued_prompt_height(self.queued_prompt_count());
        let plan_height = plan_panel_height(&self.plan_panel);
        let workflow_progress_height = self.workflows.progress_height(area.width, area.height);
        let workflow_trigger_height = self
            .workflows
            .trigger_height(&composer_text(&self.composer));
        let (slash_height, slash_preview_height) = {
            let slash_matches = self.slash_command_matches();
            (
                slash_command_menu_height(slash_matches.as_deref()),
                slash_command_preview_height(slash_matches.as_deref()),
            )
        };
        let mention_render = self
            .mention_matches()
            .map(|(kind, items, selected)| (kind, items.to_vec(), selected));
        let inline_matches = self.inline_completion_matches();
        let inline_height = inline_completion_height_when_mentions_hidden(
            inline_matches.as_deref(),
            mention_render.is_some(),
        );
        let mention_height = mention_render
            .as_ref()
            .map(|(_, matches, _)| mention::mention_menu_height(Some(matches)))
            .unwrap_or(0);
        let composer_height = composer_height(&mut self.composer, area.width);
        use roder_api::backend::BackendWidgetPlacement::{AboveEditor, BelowEditor};
        let max_widget_lines = usize::from(area.height.saturating_sub(16) / 2);
        let (above_widget, above_height) =
            self.backend_ui
                .widget(AboveEditor, self.theme, max_widget_lines);
        let (below_widget, below_height) =
            self.backend_ui
                .widget(BelowEditor, self.theme, max_widget_lines);
        let mut constraints = [Constraint::Length(0); 16];
        let top = top_layout_constraints();
        constraints[0] = top[0];
        constraints[1] = top[1];
        let mut constraint_len = 2;
        let mut push_constraint = |c: Constraint| {
            constraints[constraint_len] = c;
            constraint_len += 1;
        };
        if event_height > 0 {
            push_constraint(Constraint::Length(event_height));
        }
        if attachment_height > 0 {
            push_constraint(Constraint::Length(attachment_height));
        }
        if queue_height > 0 {
            push_constraint(Constraint::Length(queue_height));
        }
        if plan_height > 0 {
            push_constraint(Constraint::Length(plan_height));
        }
        if workflow_trigger_height > 0 {
            push_constraint(Constraint::Length(workflow_trigger_height));
        }
        if inline_height > 0 {
            push_constraint(Constraint::Length(inline_height));
        }
        if slash_preview_height > 0 {
            push_constraint(Constraint::Length(slash_preview_height));
        }
        if above_height > 0 {
            push_constraint(Constraint::Length(above_height));
        }
        push_constraint(Constraint::Length(composer_height));
        if below_height > 0 {
            push_constraint(Constraint::Length(below_height));
        }
        if workflow_progress_height > 0 {
            push_constraint(Constraint::Length(workflow_progress_height));
        }
        if slash_height > 0 {
            push_constraint(Constraint::Length(slash_height));
        }
        if mention_height > 0 {
            push_constraint(Constraint::Length(mention_height));
        }
        push_constraint(Constraint::Length(1));

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints(&constraints[..constraint_len])
            .split(area);

        let transcript_index = 1;
        f.render_widget(self.header(area.width), chunks[0]);
        let transcript_area = chunks[transcript_index];
        let (paragraph, links) = self.transcript(transcript_area);
        f.render_widget(paragraph, transcript_area);
        links.extract(f.buffer_mut(), transcript_area, &mut self.transcript_links);
        if !self.transcript_unobscured() {
            self.transcript_links.clear();
        }
        // Leave a selection readable while it is being dragged.
        if !self.mouse_selection.as_ref().is_some_and(|it| it.dragging) {
            self.timeline
                .paint_stream_effects(f.buffer_mut(), transcript_area, self.theme);
        }
        self.timeline
            .render_image_previews(f, transcript_area, mouse);
        if self.show_welcome() {
            self.welcome.render(
                f,
                chunks[transcript_index],
                self.theme,
                self.animation_frame,
            );
        }

        let mut composer_index = if event_height > 0 {
            f.render_widget(self.event_log(), chunks[transcript_index + 1]);
            transcript_index + 2
        } else {
            transcript_index + 1
        };
        if attachment_height > 0 {
            self.render_image_attachment_bar(f, chunks[composer_index], mouse);
            composer_index += 1;
        }
        if queue_height > 0 {
            self.render_queued_prompt_bar(f, chunks[composer_index], mouse);
            composer_index += 1;
        }
        if plan_height > 0 {
            f.render_widget(
                render_plan_panel(&self.plan_panel, self.theme),
                chunks[composer_index],
            );
            composer_index += 1;
        }
        if workflow_trigger_height > 0 {
            f.render_widget(
                self.workflows.trigger_line(self.theme),
                chunks[composer_index],
            );
            mouse.keys(
                f.buffer_mut(),
                chunks[composer_index],
                &[
                    ("Enter plans a workflow", KeyCode::Enter),
                    ("Esc ignores once", KeyCode::Esc),
                ],
            );
            composer_index += 1;
        }
        if inline_height > 0 {
            f.render_widget(
                self.inline_completion_menu(inline_matches.as_deref()),
                chunks[composer_index],
            );
            completion_rows(
                mouse,
                chunks[composer_index],
                MenuList::Inline,
                inline_matches.as_ref().map_or(0, Vec::len),
            );
            composer_index += 1;
        }
        if slash_preview_height > 0 {
            let slash_matches = self.slash_command_matches();
            f.render_widget(
                self.slash_command_preview(slash_matches.as_deref()),
                chunks[composer_index],
            );
            composer_index += 1;
        }
        if above_height > 0 {
            f.render_widget(above_widget, chunks[composer_index]);
            composer_index += 1;
        }
        self.render_copied_helper(f, chunks[composer_index], Instant::now());
        let composer_chrome = ComposerChrome {
            theme: self.theme,
            mode: composer_mode(&self.composer),
            policy_mode: self.policy_mode,
            agent_mode: active_agent_mode,
            model: &model_label,
        };
        render_composer(
            f,
            chunks[composer_index],
            &self.composer,
            composer_chrome,
            &composer_hints,
        );
        self.render_voice_transcribing_helper(f, chunks[composer_index]);
        self.render_plan_counter(f, chunks[composer_index], mouse);
        self.register_composer_hints(f, chunks[composer_index], &model_label, mouse);
        composer_index += 1;
        if below_height > 0 {
            f.render_widget(below_widget, chunks[composer_index]);
            composer_index += 1;
        }
        if workflow_progress_height > 0 {
            f.render_widget(
                self.workflows
                    .progress_panel(chunks[composer_index], self.theme),
                chunks[composer_index],
            );
            composer_index += 1;
        }
        if slash_height > 0 {
            let slash_matches = self.slash_command_matches();
            f.render_widget(
                self.slash_command_menu(slash_matches.as_deref()),
                chunks[composer_index],
            );
            completion_rows(
                mouse,
                chunks[composer_index],
                MenuList::Slash,
                slash_matches.as_ref().map_or(0, Vec::len),
            );
            composer_index += 1;
        }
        if mention_height > 0 {
            if let Some((kind, matches, selection)) = &mention_render {
                f.render_widget(
                    mention::mention_menu(*kind, matches, *selection, self.theme),
                    chunks[composer_index],
                );
                completion_rows(
                    mouse,
                    chunks[composer_index],
                    MenuList::Mention,
                    matches.len(),
                );
            }
            composer_index += 1;
        }
        self.render_footer(f, chunks[composer_index], mouse);

        self.render_overlays(f, area, mouse);
    }

    pub(in crate::app) fn render_overlays(
        &mut self,
        f: &mut Frame<'_>,
        area: Rect,
        mouse: &mut MouseLayer,
    ) {
        self.render_source_copy(f, area, mouse);
        self.timeline.render_patches(f, area, self.theme, mouse);
        if self.agent_activity.is_open() {
            self.agent_activity
                .render(f, area, self.theme, self.animation_frame, mouse);
        }
        if self.show_palette {
            self.render_palette_popup(f, area, mouse);
        }
        if self.show_provider_popup {
            self.render_provider_popup(f, area, mouse);
        }
        self.workflows.render_overlay(f, area, self.theme, mouse);
        if let Some(menu) = &self.claude_menu {
            menu.render(f, area, self.theme, mouse);
        }
        if self.plugin_browser.is_some() {
            self.render_plugin_browser(f, area, mouse);
        }
        if self.chrome_panel.is_some() {
            self.render_chrome_panel(f, area, mouse);
        }
        if self.review_panel.is_some() {
            self.render_review_panel(f, area, mouse);
        }
        self.render_side_chat(f, area, mouse);
        if let Some(dialog) = self.confirm_dialog.as_ref() {
            dialog::render_confirm_dialog(f, area, dialog, self.theme, mouse);
        }
        if let Some(dialog) = self.user_input_dialog.as_ref() {
            dialog::render_user_input_dialog(f, area, dialog, self.theme, mouse);
        }
        if self.show_shortcuts_dialog {
            shortcuts::render_shortcuts_dialog(f, area, self.theme, mouse);
        }
        if let Some(modal) = &self.tool_detail_modal {
            render_tool_detail_modal(f, area, modal, self.theme, mouse);
        }
        if self.context_counter_hovered {
            if let Some(counter) = self.context_window_counter() {
                render_context_window_popup(f, area, counter, self.context_breakdown, self.theme);
            }
        }
        self.render_goal_editor(f, area, mouse);
    }

    pub(in crate::app) fn render_copied_helper(
        &mut self,
        f: &mut Frame<'_>,
        composer_area: Rect,
        now: Instant,
    ) {
        if !self.copied_helper.is_some_and(|helper| helper.visible(now)) {
            self.copied_helper = None;
            return;
        }

        let Some(area) = copied_helper_area(composer_area) else {
            return;
        };
        f.render_widget(copied_helper_widget(self.theme), area);
    }

    pub(in crate::app) fn render_voice_transcribing_helper(
        &self,
        f: &mut Frame<'_>,
        composer_area: Rect,
    ) {
        if !self.voice.is_transcribing() {
            return;
        }
        let Some(area) = voice_helper_area(composer_area) else {
            return;
        };
        f.render_widget(Clear, area);
        f.render_widget(
            voice_transcribing_widget(self.theme, self.working_spinner, self.animation_frame),
            area,
        );
    }

    pub(in crate::app) fn render_plan_counter(
        &self,
        f: &mut Frame<'_>,
        composer_area: Rect,
        mouse: &mut MouseLayer,
    ) {
        let Some(area) = plan_counter_area(composer_area, &self.plan_panel) else {
            return;
        };
        f.render_widget(render_plan_counter(&self.plan_panel, self.theme), area);
        mouse.button(area, MouseAction::TogglePlan);
    }

    pub(in crate::app) fn header(&self, width: u16) -> Paragraph<'static> {
        let model_label = model_ref_label(self.agent_backend.id(), &self.provider, &self.model);
        let left = vec![
            Span::styled(" roder", self.theme.accent()),
            Span::styled(format!("  {model_label}"), self.theme.text()),
            Span::styled(
                format!("  reasoning {}", self.reasoning_effort),
                self.theme.muted(),
            ),
            Span::styled(
                format!("  thread {}", short_id(&self.thread_id)),
                self.theme.muted(),
            ),
        ];
        let mut left = left;
        if let Some(label) = self.team_ui.focused_label() {
            left.push(Span::styled(format!("  {label}"), self.theme.accent_soft()));
        }
        let turn = self
            .active_turn_id
            .as_deref()
            .map(short_id)
            .unwrap_or("idle");
        let right_style = if self.active_turn_id.is_some() {
            self.theme.running()
        } else {
            self.theme.muted()
        };
        let mut right = vec![Span::styled(turn.to_string(), right_style)];
        if let Some(counter) = self.context_window_counter() {
            right.push(Span::styled(" ", self.theme.text()));
            right.extend(counter.spans(self.theme));
        }
        Paragraph::new(line_with_gap(left, right, width, self.theme.text()))
    }

    pub(in crate::app) fn context_window_counter(&self) -> Option<ContextWindowCounter> {
        let max_tokens = u64::from(self.model_context_window?);
        (max_tokens > 0).then_some(ContextWindowCounter {
            used_tokens: self.context_window_tokens,
            max_tokens,
            hovered: self.context_counter_hovered,
        })
    }

    pub(in crate::app) fn transcript(
        &mut self,
        area: Rect,
    ) -> (Paragraph<'static>, Arc<transcript_hyperlinks::LinkTargets>) {
        let (render, links) =
            self.timeline
                .render_with_links(self.theme, area, self.animation_frame);
        self.selectable_lines = selectable_lines_from_text(&render.text, area, render.text_scroll);
        let text = if let Some(selection) = &self.mouse_selection {
            if selection.dragging {
                highlight_selection(render.text, area, render.text_scroll, selection, self.theme)
            } else {
                render.text
            }
        } else {
            render.text
        };
        (
            Paragraph::new(text)
                .style(self.theme.text())
                .scroll((render.text_scroll, 0))
                .wrap(Wrap { trim: false }),
            links,
        )
    }
}
