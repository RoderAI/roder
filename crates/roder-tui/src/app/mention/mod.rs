//! Inline `@file`, `@plugin` and `$skill` autocomplete for the composer.
//!
//! Typing `@` searches workspace files and, in Flash, installed plugins.
//! Selecting a file inserts an `@<path>` token. Typing `$` opens a fuzzy
//! skill picker; selecting a skill inserts a `$<name>` token, which the
//! backend resolves into a direct skill invocation
//! (`roder_skills::parse_skill_invocations`).
//!
//! Both popups navigate with Up/Down, accept with Tab/Enter, and close with Esc.

mod matching;
mod native;
#[cfg(test)]
mod tests;

use std::path::Path;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ignore::WalkBuilder;
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::Paragraph;
use roder_api::skills::SkillDescriptor;

use super::{AppClient, Theme, TuiApp};

impl<C> TuiApp<C>
where
    C: AppClient,
{
    /// Re-derive the mention popup from the cursor position after a composer
    /// edit. Lazily loads the file/skill catalog the first time each picker is
    /// opened, and closes the popup when the cursor leaves a mention token.
    pub(super) async fn update_mention_popup(&mut self, native: bool) {
        let Some(token) = self.current_mention_token() else {
            self.mention.popup = None;
            return;
        };
        let previous = self.mention.popup.as_ref();
        if previous.is_some_and(|p| p.kind == token.kind && p.query == token.query) {
            return;
        }
        let limit = if native {
            MAX_NATIVE_MENTIONS
        } else {
            MAX_VISIBLE_MENTIONS
        };
        let matches = match token.kind {
            MentionKind::File => {
                if native && previous.is_none_or(|p| p.kind != MentionKind::File) {
                    self.mention.plugins = self.installed_plugin_mentions().await;
                }
                if self.project.ssh_path().is_some() {
                    let response = self
                        .client
                        .send_request(roder_protocol::JsonRpcRequest {
                            jsonrpc: "2.0".into(),
                            id: Some(1.into()),
                            method: "workspace/files/query".into(),
                            params: Some(serde_json::json!({
                                "workspaceId": self.workspace_id,
                                "rootId": self.root_id,
                                "query": token.query,
                                "limit": MAX_NATIVE_MENTIONS,
                            })),
                        })
                        .await;
                    self.mention.file_cache = Some(
                        super::decode_response::<roder_protocol::WorkspaceFilesQueryResult>(
                            response,
                        )
                        .map(|r| r.matches.into_iter().map(|m| m.entry.path).collect())
                        .unwrap_or_default(),
                    );
                } else if self.mention.file_cache.is_none() {
                    self.mention.file_cache = self
                        .project
                        .local_dir()
                        .as_deref()
                        .map(walk_workspace_files);
                }
                let files = self.mention.file_cache.as_deref().unwrap_or_default();
                let file_rows = file_matches(files, &token.query, limit);
                if native {
                    self.mention.reference_rows(&token.query, file_rows)
                } else {
                    file_rows
                }
            }
            MentionKind::Skill => {
                if self.mention.skills.is_empty() {
                    self.mention.skills = match self.skills_list().await {
                        Ok(result) if !result.skills.is_empty() => skill_candidates(&result.skills),
                        _ => skill_candidates(&self.skill_completion_cache),
                    };
                }
                candidate_matches(&self.mention.skills, &token.query, limit)
            }
        };
        self.mention.popup = Some(MentionPopup {
            kind: token.kind,
            query: token.query,
            matches,
            selection: 0,
        });
    }

    fn current_mention_token(&self) -> Option<MentionToken> {
        if self.composer.selection_range().is_some() {
            return None;
        }
        let (row, col) = self.composer.cursor();
        let line = self.composer.lines().get(row)?;
        active_mention_token(line, col)
    }

    /// Handle navigation/accept/dismiss keys while a mention popup is open.
    /// Returns `true` when the key was consumed; character edits fall through so
    /// the composer updates and [`Self::update_mention_popup`] re-filters.
    pub(super) fn handle_mention_key(&mut self, key: KeyEvent) -> bool {
        if self.mention_matches().is_none() {
            return false;
        }
        match key.code {
            KeyCode::Esc => {
                self.mention.popup = None;
                true
            }
            KeyCode::Up if key.modifiers.is_empty() => {
                self.move_mention_selection(-1);
                true
            }
            KeyCode::Down if key.modifiers.is_empty() => {
                self.move_mention_selection(1);
                true
            }
            KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.move_mention_selection(-1);
                true
            }
            KeyCode::Char('j') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.move_mention_selection(1);
                true
            }
            KeyCode::Tab | KeyCode::Enter if key.modifiers.is_empty() => {
                self.accept_mention();
                true
            }
            _ => false,
        }
    }

    pub(super) fn select_mention(&mut self, index: usize) {
        if let Some(popup) = self.mention.popup.as_mut() {
            popup.selection = index;
        }
    }

    fn move_mention_selection(&mut self, delta: isize) {
        let Some(popup) = self.mention.popup.as_mut() else {
            return;
        };
        let count = popup.matches.len();
        if count == 0 {
            popup.selection = 0;
            return;
        }
        popup.selection = (popup.selection as isize + delta).rem_euclid(count as isize) as usize;
    }

    /// Replace the active `@`/`$` token with the selected entry and a trailing
    /// space, then close the popup.
    pub(super) fn accept_mention(&mut self) {
        let Some(popup) = self.mention.popup.take() else {
            return;
        };
        let Some(token) = self.current_mention_token() else {
            return;
        };
        if token.kind != popup.kind || token.query != popup.query {
            return;
        }
        let Some(matched) = popup.matches.get(popup.selection) else {
            return;
        };
        // The cursor sits at the end of the token, so the sigil and query are
        // the `query.len() + 1` characters immediately behind it.
        let to_delete = token.query.chars().count() + 1;
        for _ in 0..to_delete {
            self.composer.delete_char();
        }
        let (row, col) = self.composer.cursor();
        let next = self.composer.lines()[row].chars().nth(col);
        self.composer.insert_str(&matched.insert);
        if next.is_none() {
            self.composer.insert_char(' ');
        } else if next == Some(' ') {
            self.composer.move_cursor(tui_textarea::CursorMove::Forward);
        }
    }

    /// Current popup kind, ranked matches, and clamped selection, or `None` when
    /// no popup is active, the cursor has left the token, or nothing matches.
    pub(super) fn mention_matches(&self) -> Option<(MentionKind, &[MentionMatch], usize)> {
        let popup = self.mention.popup.as_ref()?;
        let token = self.current_mention_token()?;
        if token.kind != popup.kind || token.query != popup.query || popup.matches.is_empty() {
            return None;
        }
        Some((popup.kind, &popup.matches, popup.selection))
    }
}

/// Maximum rows shown in a mention popup.
pub(super) const MAX_VISIBLE_MENTIONS: usize = 12;
/// Native pickers scroll. Request the same window of results on both hosts.
const MAX_NATIVE_MENTIONS: usize = 80;
/// Upper bound on workspace files scanned for the `@` picker. Keeps the walk
/// bounded on very large trees; truncation is silent because the fuzzy filter
/// surfaces the relevant matches regardless of catalog order.
const MAX_WORKSPACE_FILES: usize = 20_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum MentionKind {
    File,
    Skill,
}

impl MentionKind {
    fn sigil(self) -> char {
        match self {
            Self::File => '@',
            Self::Skill => '$',
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::File => "Files",
            Self::Skill => "Skills",
        }
    }
}

/// A live mention picker anchored to a token in the composer.
#[derive(Clone, Debug)]
pub(super) struct MentionPopup {
    pub(super) kind: MentionKind,
    pub(super) query: String,
    pub(super) selection: usize,
    matches: Vec<MentionMatch>,
}

/// One row offered by a mention popup.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct MentionMatch {
    /// Text inserted into the composer (without the trailing space).
    pub(super) insert: String,
    /// Primary label shown in the popup.
    pub(super) title: String,
    /// Optional secondary description.
    pub(super) subtitle: Option<String>,
}

/// Composer-mention state bundled so the two `TuiApp` constructors only need a
/// single `MentionState::default()` field initializer.
#[derive(Default)]
pub(super) struct MentionState {
    pub(super) popup: Option<MentionPopup>,
    /// Workspace-relative file paths, walked lazily the first time `@` is used.
    pub(super) file_cache: Option<Vec<String>>,
    /// Skill candidates, populated lazily the first time `$` is used.
    pub(super) skills: Vec<MentionCandidate>,
    plugins: Vec<MentionCandidate>,
}

/// A pre-rendered skill or plugin candidate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct MentionCandidate {
    pub(super) insert: String,
    pub(super) title: String,
    pub(super) subtitle: Option<String>,
    /// Lowercased text searched by the fuzzy filter.
    haystacks: Vec<String>,
}

/// The mention token under the cursor, if the cursor sits at the end of a
/// `@`/`$` token whose sigil is preceded by whitespace or start-of-line.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct MentionToken {
    pub(super) kind: MentionKind,
    pub(super) query: String,
}

fn is_token_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '-' | '_' | '.' | '/' | ':')
}

/// Detect a mention token on `line` with the cursor at character column `col`.
///
/// Returns `Some` only when the cursor is at the end of the token (the next
/// character, if any, is not a token character), the run is introduced by an
/// `@` or `$` sigil, and the sigil itself is at start-of-line or preceded by
/// whitespace. This deliberately avoids triggering inside `foo@bar` emails or
/// mid-word `$` usage.
pub(super) fn active_mention_token(line: &str, col: usize) -> Option<MentionToken> {
    // The textarea counts Unicode scalars. Find the caret byte offset without
    // copying an entire (potentially pasted) line for every key event.
    let (last, ch) = line.char_indices().nth(col.checked_sub(1)?)?;
    let (before, after) = line.split_at(last + ch.len_utf8());
    // Cursor must sit at the end of the token, not inside it.
    if after.starts_with(is_token_char) {
        return None;
    }
    let prefix = before.trim_end_matches(is_token_char);
    let mut chars = prefix.chars().rev();
    let kind = match chars.next()? {
        '@' => MentionKind::File,
        '$' => MentionKind::Skill,
        _ => return None,
    };
    // The sigil must begin a word (start-of-line or after whitespace).
    if chars.next().is_some_and(|ch| !ch.is_whitespace()) {
        return None;
    }
    let query = &before[prefix.len()..];
    // Avoid opening the skill list on shell paths and currency amounts.
    if kind == MentionKind::Skill
        && (query.contains('/')
            || (!query.is_empty() && query.chars().all(|c| c.is_ascii_digit() || c == '.')))
    {
        return None;
    }
    Some(MentionToken {
        kind,
        query: query.to_owned(),
    })
}

/// Build the skill cache from a catalog. Skills are offered regardless of their
/// enabled state because a direct `$name` invocation activates them per turn.
pub(super) use matching::{
    candidate_matches, file_matches, mention_menu, mention_menu_height, skill_candidates,
    walk_workspace_files,
};
