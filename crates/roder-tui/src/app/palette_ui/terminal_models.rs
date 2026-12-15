use super::*;

impl<C: AppClient> TuiApp<C> {
    pub(in crate::app) async fn open_model_search(&mut self) {
        self.open_native_model_picker("models");
    }

    pub(super) fn recent_model_matches(&self) -> Vec<PaletteMatch<'_>> {
        let mut matches = search_palette(&self.palette_entries, "", Some("models"));
        matches.sort_by_key(|matched| {
            self.native_models
                .recent
                .iter()
                .position(|id| *id == matched.entry.item.id)
                .unwrap_or(usize::MAX)
        });
        matches
    }

    fn model_effort_index(&self, option: &ProviderOption) -> Option<usize> {
        let levels = &option.reasoning_options;
        self.native_models
            .effort_override
            .filter(|&i| i < levels.len())
            .or_else(|| {
                self.palette_query.split_whitespace().find_map(|term| {
                    levels
                        .iter()
                        .position(|r| r.effort.eq_ignore_ascii_case(term))
                })
            })
            .or_else(|| self.model_row_effort_index(option))
    }

    pub(super) fn cycle_model_effort(&mut self, forward: bool) {
        let matches = self.palette_matches();
        let Some(row) = matches.get(self.palette_state.selected().unwrap_or(0)) else {
            return;
        };
        if let PaletteAction::SwitchModel {
            provider,
            model,
            reasoning: None,
        } = &row.entry.action
            && let Some(option) = self.palette_model_option(provider, model)
            && let Some(index) = self.model_effort_index(option)
        {
            let count = option.reasoning_options.len();
            let step = if forward { 1 } else { count - 1 };
            self.native_models.effort_override = Some((index + step) % count);
        }
    }

    pub(super) fn apply_model_effort(&self, action: &mut PaletteAction) {
        if let PaletteAction::SwitchModel {
            provider,
            model,
            reasoning,
        } = action
            && reasoning.is_none()
            && let Some(option) = self.palette_model_option(provider, model)
            && let Some(index) = self.model_effort_index(option)
        {
            *reasoning = Some(option.reasoning_options[index].effort.clone());
        }
    }

    pub(super) fn model_search_block(&self, row: Option<&PaletteMatch<'_>>) -> Block<'static> {
        let theme = self.theme.palette();
        let title = if self.native_models.loading {
            " Loading models... ".to_owned()
        } else if self.native_models.load_failed {
            " Could not load models. Reopen /models to retry. ".to_owned()
        } else {
            format!(" Models /{} ", self.palette_query)
        };
        let mut detail = String::new();
        if let Some(row) = row
            && let PaletteAction::SwitchModel {
                provider,
                model,
                reasoning,
            } = &row.entry.action
            && let Some(option) = self.palette_model_option(provider, model)
        {
            if !provider_is_configured_for_picker(
                &option.provider_auth_type,
                option.provider_authenticated,
            ) {
                detail.push_str("Sign-in required  ");
            } else if self.native_entry_active(&row.entry.action) {
                detail.push_str("Current  ");
            } else {
                detail.push_str("Ready  ");
            }
            if let Some(effort) = reasoning {
                detail.push_str(&format!("[{effort}] "));
            } else if let Some(index) = self.model_effort_index(option) {
                detail.push_str("< > ");
                for (i, level) in option.reasoning_options.iter().enumerate() {
                    if i == index {
                        detail.push_str(&format!("[{}] ", level.effort));
                    } else {
                        detail.push_str(&level.effort);
                        detail.push(' ');
                    }
                }
            }
        }
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(theme.border))
            .style(Style::default().fg(theme.text).bg(theme.surface_bg))
            .title(Span::styled(title, Style::default().fg(theme.accent)))
            .title_bottom(Span::styled(
                format!(" {detail} Enter apply  Esc cancel "),
                Style::default().fg(theme.accent),
            ))
    }
}
