//! Slash-command and inline keyboard completion.
use super::*;

impl<C: AppClient> TuiApp<C> {
    pub(in crate::app) async fn handle_slash_command_key(&mut self, key: KeyEvent) -> bool {
        if key.modifiers != KeyModifiers::NONE {
            return false;
        }
        let input = composer_text(&self.composer);
        if commands::slash_query(&input).is_some() {
            self.refresh_command_catalog().await;
        }
        if self.image_attachments.is_empty() && key.code == KeyCode::Enter {
            if let Some((name, args)) = commands::command_invocation(&input, &self.command_catalog)
            {
                self.run_slash_command_invocation(name, args).await;
                return true;
            }
            if let Some((name, args)) = commands::selected_invocation(
                &input,
                &self.command_catalog,
                self.slash_command_selection,
            ) {
                self.run_slash_command_invocation(name, args).await;
                return true;
            }
        }

        let match_count = self
            .slash_command_matches()
            .map(|matches| matches.len().min(MAX_VISIBLE_SLASH_COMMANDS))
            .unwrap_or_default();
        let has_matches = match_count > 0;
        if !has_matches {
            return false;
        }
        self.slash_command_selection = self.slash_command_selection.min(match_count - 1);

        match key.code {
            KeyCode::Up => {
                self.move_slash_command_selection(-1);
                true
            }
            KeyCode::Down => {
                self.move_slash_command_selection(1);
                true
            }
            KeyCode::Tab => {
                if let Some(completed) = commands::accepted_completion(
                    &composer_text(&self.composer),
                    &self.command_catalog,
                    self.slash_command_selection,
                ) {
                    self.composer = composer_textarea(self.theme);
                    self.composer.insert_str(completed);
                }
                self.slash_command_selection = 0;
                true
            }
            _ => false,
        }
    }

    pub(in crate::app) fn move_slash_command_selection(&mut self, delta: isize) {
        let count = self
            .slash_command_matches()
            .map(|matches| matches.len().min(MAX_VISIBLE_SLASH_COMMANDS))
            .unwrap_or_default();
        if count == 0 {
            self.slash_command_selection = 0;
            return;
        }
        self.slash_command_selection =
            (self.slash_command_selection as isize + delta).rem_euclid(count as isize) as usize;
    }

    pub(in crate::app) async fn handle_inline_completion_key(&mut self, key: KeyEvent) -> bool {
        if key.modifiers != KeyModifiers::NONE {
            return false;
        }
        let Some(matches) = self.inline_completion_matches() else {
            return false;
        };
        if matches.is_empty() {
            return false;
        }
        self.inline_completion_selection = self.inline_completion_selection.min(
            matches
                .len()
                .min(MAX_VISIBLE_INLINE_COMPLETIONS)
                .saturating_sub(1),
        );
        match key.code {
            KeyCode::Up => {
                self.move_inline_completion_selection(-1);
                true
            }
            KeyCode::Down => {
                self.move_inline_completion_selection(1);
                true
            }
            KeyCode::Tab | KeyCode::Enter => {
                if let Some(item) = matches.get(self.inline_completion_selection).cloned() {
                    self.accept_inline_completion(item);
                }
                true
            }
            _ => false,
        }
    }

    pub(in crate::app) fn move_inline_completion_selection(&mut self, delta: isize) {
        let count = self
            .inline_completion_matches()
            .map(|matches| matches.len().min(MAX_VISIBLE_INLINE_COMPLETIONS))
            .unwrap_or_default();
        if count == 0 {
            self.inline_completion_selection = 0;
            return;
        }
        self.inline_completion_selection =
            (self.inline_completion_selection as isize + delta).rem_euclid(count as isize) as usize;
    }

    pub(in crate::app) fn accept_inline_completion(&mut self, item: InlineCompletionItem) {
        self.composer = composer_textarea(self.theme);
        self.composer.insert_str(item.insertion_text());
        self.inline_completion_selection = 0;
    }

    pub(in crate::app) fn inline_completion_matches(&self) -> Option<Vec<InlineCompletionItem>> {
        let input = composer_text(&self.composer);
        let query = inline_completion_query(&input)?;
        Some(match query.kind {
            InlineCompletionKind::File => {
                matching_file_completions(&self.file_completion_cache, query.term)
            }
            InlineCompletionKind::Skill => {
                matching_skill_completions(&self.skill_completion_cache, query.term)
            }
        })
    }
}
