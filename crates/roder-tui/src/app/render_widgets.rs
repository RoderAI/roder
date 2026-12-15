use super::*;

pub(in crate::app) fn image_attachment_height(count: usize) -> u16 {
    if count == 0 {
        0
    } else {
        (count as u16 + 1).clamp(2, 4)
    }
}

pub(in crate::app) fn image_attachment_remove_buttons(
    area: Rect,
    count: usize,
) -> Vec<ImageAttachmentRemoveButton> {
    if count == 0 || area.width < 3 || area.height < 2 {
        return Vec::new();
    }
    let first_visible_index = count.saturating_sub(3);
    let visible_count = count.min(3).min(usize::from(area.height.saturating_sub(1)));
    let x = area.x + area.width.saturating_sub(3);
    (0..visible_count)
        .map(|row| ImageAttachmentRemoveButton {
            index: first_visible_index + row,
            area: Rect::new(x, area.y + 1 + row as u16, 3, 1),
        })
        .collect()
}

pub(in crate::app) fn copied_helper_widget(theme: Theme) -> Paragraph<'static> {
    Paragraph::new(Line::from(vec![
        Span::styled("✓ ", theme.accent()),
        Span::styled(COPIED_HELPER_LABEL, theme.muted()),
    ]))
}

pub(in crate::app) fn copied_helper_area(composer_area: Rect) -> Option<Rect> {
    if composer_area.y == 0 || composer_area.width == 0 {
        return None;
    }

    let width = copied_helper_width().min(composer_area.width);
    Some(Rect::new(
        composer_area.x + composer_area.width.saturating_sub(width + 2),
        composer_area.y - 1,
        width,
        1,
    ))
}

pub(in crate::app) fn copied_helper_width() -> u16 {
    (2 + COPIED_HELPER_LABEL.chars().count()) as u16
}

pub(in crate::app) fn voice_transcribing_widget(
    theme: Theme,
    spinner: WorkingSpinner,
    frame: u64,
) -> Paragraph<'static> {
    Paragraph::new(Line::from(vec![
        Span::styled(
            format!(" {} ", padded_spinner_frame(spinner, frame)),
            theme.running(),
        ),
        Span::styled("transcribing...", theme.muted()),
    ]))
}

pub(in crate::app) fn voice_helper_area(composer_area: Rect) -> Option<Rect> {
    if composer_area.width == 0 {
        return None;
    }
    let width = voice_helper_width().min(composer_area.width);
    Some(Rect::new(
        composer_area.x + composer_area.width.saturating_sub(width + 2),
        composer_area.y,
        width,
        1,
    ))
}

pub(in crate::app) fn voice_helper_width() -> u16 {
    20
}

pub(in crate::app) fn queued_prompt_height(count: usize) -> u16 {
    if count == 0 {
        0
    } else {
        (count.min(3) + 1 + usize::from(count > 3)) as u16
    }
}

pub(in crate::app) fn queued_prompt_line(
    index: usize,
    display: &str,
    theme: Theme,
) -> Line<'static> {
    Line::from(vec![
        Span::styled("↳ ", theme.subtle()),
        Span::styled(truncate(display, 72), theme.muted()),
        Span::styled(format!("  #{}", index + 1), theme.subtle()),
    ])
}

pub(in crate::app) fn queued_prompt_action_label(action: QueuedPromptAction) -> &'static str {
    match action {
        QueuedPromptAction::Edit => "edit",
        QueuedPromptAction::Steer => "steer",
        QueuedPromptAction::Delete => "del",
    }
}

pub(in crate::app) fn queued_prompt_action_style(
    action: QueuedPromptAction,
    theme: Theme,
    hovered: bool,
) -> Style {
    let base = match action {
        QueuedPromptAction::Edit => theme.subtle(),
        QueuedPromptAction::Steer => theme.accent_soft(),
        QueuedPromptAction::Delete => theme.error(),
    };
    if hovered {
        base.bg(theme.dialog_key_bg)
    } else {
        base
    }
}

pub(in crate::app) fn queued_prompt_buttons(area: Rect, count: usize) -> Vec<QueuedPromptButton> {
    let mut buttons = Vec::new();
    let visible = count.min(3);
    for index in 0..visible {
        let row = area.y.saturating_add(1 + index as u16);
        if row >= area.y.saturating_add(area.height) {
            break;
        }
        let delete_width = 4;
        let steer_width = 6;
        let edit_width = 5;
        let delete_x = area
            .x
            .saturating_add(area.width.saturating_sub(delete_width));
        let steer_x = delete_x.saturating_sub(steer_width + 1);
        let edit_x = steer_x.saturating_sub(edit_width + 1);
        buttons.push(QueuedPromptButton {
            index,
            action: QueuedPromptAction::Edit,
            area: Rect::new(edit_x, row, edit_width, 1),
        });
        buttons.push(QueuedPromptButton {
            index,
            action: QueuedPromptAction::Steer,
            area: Rect::new(steer_x, row, steer_width, 1),
        });
        buttons.push(QueuedPromptButton {
            index,
            action: QueuedPromptAction::Delete,
            area: Rect::new(delete_x, row, delete_width, 1),
        });
    }
    buttons
}

pub(in crate::app) fn event_log_height(show_event_log: bool, event_count: usize) -> u16 {
    if show_event_log {
        (event_count as u16 + 2).clamp(3, 8)
    } else {
        0
    }
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) fn event_log(&self) -> Paragraph<'static> {
        let lines = self
            .events
            .iter()
            .rev()
            .take(6)
            .rev()
            .map(|event| {
                Line::from(vec![
                    Span::styled("• ", self.theme.subtle()),
                    Span::styled(event.to_string(), self.theme.muted()),
                ])
            })
            .collect::<Vec<_>>();

        let text = if lines.is_empty() {
            Text::from(Line::from(Span::styled(
                "No events yet.",
                self.theme.muted().add_modifier(Modifier::ITALIC),
            )))
        } else {
            Text::from(lines)
        };

        Paragraph::new(text)
            .block(
                Block::default()
                    .borders(Borders::TOP)
                    .border_style(self.theme.border())
                    .title(Span::styled(" events ", self.theme.muted())),
            )
            .wrap(Wrap { trim: false })
    }
    pub(in crate::app) fn render_image_attachment_bar(&mut self, f: &mut Frame<'_>, area: Rect) {
        f.render_widget(self.image_attachment_bar(), area);
        self.last_image_attachment_remove_buttons =
            image_attachment_remove_buttons(area, self.image_attachments.len());
        for button in &self.last_image_attachment_remove_buttons {
            f.render_widget(Clear, button.area);
            f.render_widget(Paragraph::new("[x]").style(self.theme.error()), button.area);
        }
    }

    pub(in crate::app) fn image_attachment_bar(&self) -> Paragraph<'static> {
        let hidden = self.image_attachments.len().saturating_sub(3);
        let mut lines = self
            .image_attachments
            .iter()
            .rev()
            .take(3)
            .rev()
            .map(|attachment| {
                Line::from(vec![
                    Span::styled("image ", self.theme.accent_soft()),
                    Span::styled(attachment.label(), self.theme.text()),
                    Span::styled(
                        attachment
                            .path()
                            .map_or_else(String::new, |path| format!("  {}", path.display())),
                        self.theme.muted(),
                    ),
                ])
            })
            .collect::<Vec<_>>();
        if hidden > 0 {
            lines.push(Line::from(Span::styled(
                format!("+{hidden} more image{}", plural_s(hidden)),
                self.theme.muted(),
            )));
        }
        Paragraph::new(Text::from(lines))
            .block(
                Block::default()
                    .borders(Borders::TOP)
                    .border_style(self.theme.border())
                    .title(Span::styled(" attached images ", self.theme.muted())),
            )
            .wrap(Wrap { trim: false })
    }

    pub(in crate::app) fn render_queued_prompt_bar(&mut self, f: &mut Frame<'_>, area: Rect) {
        f.render_widget(self.queued_prompt_bar(), area);
        let indices = self
            .visible_queued_prompts()
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        self.last_queued_prompt_buttons = queued_prompt_buttons(area, indices.len());
        for button in &mut self.last_queued_prompt_buttons {
            button.index = indices[button.index];
        }
        for button in &self.last_queued_prompt_buttons {
            let hovered = self.hovered_queued_prompt_button == Some((button.index, button.action));
            f.render_widget(Clear, button.area);
            f.render_widget(
                Paragraph::new(queued_prompt_action_label(button.action)).style(
                    queued_prompt_action_style(button.action, self.theme, hovered),
                ),
                button.area,
            );
        }
    }

    pub(in crate::app) fn queued_prompt_bar(&self) -> Paragraph<'static> {
        let hidden = self.queued_prompt_count().saturating_sub(3);
        let mut lines = Vec::new();
        lines.push(Line::from(vec![
            Span::styled("Queued follow-up inputs", self.theme.strong()),
            Span::styled(
                if self.queue_paused() {
                    "  paused: empty Enter resumes"
                } else {
                    "  Up edits, Alt+Up/Down reorders"
                },
                self.theme.subtle(),
            ),
        ]));
        lines.extend(
            self.visible_queued_prompts()
                .take(3)
                .enumerate()
                .map(|(index, (_, prompt))| queued_prompt_line(index, &prompt.display, self.theme)),
        );
        if hidden > 0 {
            lines.push(Line::from(Span::styled(
                format!("↳ ... {hidden} more queued input{}", plural_s(hidden)),
                self.theme.muted(),
            )));
        }
        Paragraph::new(Text::from(lines))
            .style(self.theme.text())
            .wrap(Wrap { trim: false })
    }

    pub(in crate::app) fn slash_command_menu(
        &self,
        matches: Option<&[&CommandDescriptor]>,
    ) -> Paragraph<'static> {
        let Some(matches) = matches else {
            return Paragraph::new(Text::default());
        };
        let selected_index = self.slash_command_selection.min(
            matches
                .len()
                .min(MAX_VISIBLE_SLASH_COMMANDS)
                .saturating_sub(1),
        );
        let visible = matches
            .iter()
            .take(MAX_VISIBLE_SLASH_COMMANDS)
            .enumerate()
            .map(|(index, command)| {
                let selected = index == selected_index;
                let marker = if selected { ">" } else { " " };
                let style = if selected {
                    self.theme.selected()
                } else {
                    self.theme.text()
                };
                let mut spans = vec![
                    Span::styled(format!(" {marker} "), self.theme.subtle()),
                    Span::styled(format!("/{}", command.name), style),
                ];
                if let Some(hint) = &command.argument_hint {
                    spans.push(Span::styled(format!(" {hint}"), self.theme.subtle()));
                }
                if let Some(description) = &command.description {
                    spans.push(Span::styled(
                        format!(" - {}", truncate(description, 72)),
                        self.theme.muted(),
                    ));
                }
                if let Some(warning) = commands::command_warning(command) {
                    spans.push(Span::styled(format!("  {warning}"), self.theme.shell()));
                }
                Line::from(spans)
            });
        let mut lines = Vec::new();
        lines.push(Line::from(vec![
            Span::styled(" Slash commands", self.theme.strong()),
            Span::styled(
                "  tab complete  enter run  up/down select",
                self.theme.subtle(),
            ),
        ]));
        lines.extend(visible);

        Paragraph::new(Text::from(lines)).style(self.theme.text())
    }

    pub(in crate::app) fn inline_completion_menu(
        &self,
        matches: Option<&[InlineCompletionItem]>,
    ) -> Paragraph<'static> {
        let Some(matches) = matches else {
            return Paragraph::new(Text::default());
        };
        let input = composer_text(&self.composer);
        let Some(query) = inline_completion_query(&input) else {
            return Paragraph::new(Text::default());
        };
        let selected_index = self.inline_completion_selection.min(
            matches
                .len()
                .min(MAX_VISIBLE_INLINE_COMPLETIONS)
                .saturating_sub(1),
        );
        let title = match query.kind {
            InlineCompletionKind::File => " File mentions",
            InlineCompletionKind::Skill => " Skills",
        };
        let hint = match query.kind {
            InlineCompletionKind::File => "  tab/enter insert @file  up/down select",
            InlineCompletionKind::Skill => "  tab/enter insert $skill  up/down select",
        };
        let mut lines = vec![Line::from(vec![
            Span::styled(title, self.theme.strong()),
            Span::styled(hint, self.theme.subtle()),
        ])];
        lines.extend(
            matches
                .iter()
                .take(MAX_VISIBLE_INLINE_COMPLETIONS)
                .enumerate()
                .map(|(index, item)| {
                    let selected = index == selected_index;
                    let marker = if selected { ">" } else { " " };
                    let style = if selected {
                        self.theme.selected()
                    } else {
                        self.theme.text()
                    };
                    let mut spans = vec![Span::styled(format!(" {marker} "), self.theme.subtle())];
                    match item {
                        InlineCompletionItem::File(file) => {
                            spans.push(Span::styled(format!("@{}", file.path), style));
                        }
                        InlineCompletionItem::Skill(skill) => {
                            spans.push(Span::styled(format!("${}", skill.name), style));
                            spans.push(Span::styled(
                                format!(" - {}", truncate(&skill.description, 72)),
                                self.theme.muted(),
                            ));
                        }
                    }
                    Line::from(spans)
                }),
        );
        Paragraph::new(Text::from(lines)).style(self.theme.text())
    }

    pub(in crate::app) fn slash_command_preview(
        &self,
        matches: Option<&[&CommandDescriptor]>,
    ) -> Paragraph<'static> {
        let command = matches.and_then(|matches| {
            matches
                .get(
                    self.slash_command_selection
                        .min(matches.len().saturating_sub(1)),
                )
                .copied()
        });
        let Some(command) = command else {
            return Paragraph::new(Text::default());
        };
        let mut spans = vec![
            Span::styled(" Preview collapsed ", self.theme.subtle()),
            Span::styled(format!("/{}", command.name), self.theme.accent()),
        ];
        if let Some(description) = command.description.as_deref() {
            spans.push(Span::styled(
                format!(" -> {}", truncate(description, 96)),
                self.theme.muted(),
            ));
        }
        if let Some(warning) = commands::command_warning(command) {
            spans.push(Span::styled(format!("  {warning}"), self.theme.shell()));
        }
        Paragraph::new(Line::from(spans)).style(self.theme.text())
    }
}
