//! Inline `@file` and `$skill` autocomplete for the composer.
//!
//! Typing `@` opens a fuzzy file picker over the workspace; selecting a file
//! inserts an `@<path>` token the agent can read. Typing `$` opens a fuzzy
//! skill picker; selecting a skill inserts a `$<name>` token, which the
//! backend resolves into a direct skill invocation
//! (`roder_skills::parse_skill_invocations`).
//!
//! Both popups mirror the existing slash-command menu: they live below the
//! composer, navigate with Up/Down, accept with Tab/Enter, and close with Esc.

mod matching;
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
    pub(super) async fn update_mention_popup(&mut self) {
        let Some(token) = self.current_mention_token() else {
            self.mention.popup = None;
            return;
        };
        match token.kind {
            MentionKind::File => {
                if self.ssh_workspace.is_some() {
                    let response=self.client.send_request(roder_protocol::JsonRpcRequest {
                        jsonrpc:"2.0".into(),id:Some(1.into()),method:"workspace/files/query".into(),
                        params:Some(serde_json::json!({"workspaceId":self.workspace_id,"rootId":self.root_id,"query":token.query,"limit":80})),
                    }).await;
                    self.mention.file_cache = Some(
                        super::decode_response::<roder_protocol::WorkspaceFilesQueryResult>(
                            response,
                        )
                        .map(|r| r.matches.into_iter().map(|m| m.entry.path).collect())
                        .unwrap_or_default(),
                    );
                } else if self.mention.file_cache.is_none() {
                    let root =
                        std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
                    self.mention.file_cache = Some(walk_workspace_files(&root));
                }
            }
            MentionKind::Skill => {
                if self.mention.skills.is_empty()
                    && let Ok(result) = self.skills_list().await
                {
                    self.mention.skills = skill_candidates(&result.skills);
                }
            }
        }
        match self.mention.popup.as_mut() {
            Some(popup) if popup.kind == token.kind => {
                if popup.query != token.query {
                    popup.query = token.query;
                    popup.selection = 0;
                }
            }
            _ => {
                self.mention.popup = Some(MentionPopup {
                    kind: token.kind,
                    query: token.query,
                    selection: 0,
                });
            }
        }
    }

    fn current_mention_token(&self) -> Option<MentionToken> {
        let (row, col) = self.composer.cursor();
        let line = self.composer.lines().get(row)?;
        active_mention_token(line, col)
    }

    /// Handle navigation/accept/dismiss keys while a mention popup is open.
    /// Returns `true` when the key was consumed; character edits fall through so
    /// the composer updates and [`Self::update_mention_popup`] re-filters.
    pub(super) async fn handle_mention_key(&mut self, key: KeyEvent) -> bool {
        if self.mention.popup.is_none() {
            return false;
        }
        match key.code {
            KeyCode::Esc => {
                self.mention.popup = None;
                true
            }
            KeyCode::Up => {
                self.move_mention_selection(-1);
                true
            }
            KeyCode::Down => {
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
            KeyCode::Tab | KeyCode::Enter => {
                self.accept_mention();
                true
            }
            _ => false,
        }
    }

    fn move_mention_selection(&mut self, delta: isize) {
        let count = self
            .mention_matches()
            .map(|(_, matches, _)| matches.len())
            .unwrap_or(0);
        let Some(popup) = self.mention.popup.as_mut() else {
            return;
        };
        if count == 0 {
            popup.selection = 0;
            return;
        }
        popup.selection = (popup.selection as isize + delta).rem_euclid(count as isize) as usize;
    }

    /// Replace the active `@`/`$` token with the selected entry and a trailing
    /// space, then close the popup.
    pub(super) fn accept_mention(&mut self) {
        let Some((_, matches, selection)) = self.mention_matches() else {
            self.mention.popup = None;
            return;
        };
        let (Some(matched), Some(token)) = (
            matches.get(selection).cloned(),
            self.current_mention_token(),
        ) else {
            self.mention.popup = None;
            return;
        };
        // The cursor sits at the end of the token, so the sigil and query are
        // the `query.len() + 1` characters immediately behind it.
        let to_delete = token.query.chars().count() + 1;
        for _ in 0..to_delete {
            self.composer.delete_char();
        }
        self.composer.insert_str(format!("{} ", matched.insert));
        self.mention.popup = None;
    }

    /// Current popup kind, ranked matches, and clamped selection, or `None` when
    /// no popup is active, the cursor has left the token, or nothing matches.
    pub(super) fn mention_matches(&self) -> Option<(MentionKind, Vec<MentionMatch>, usize)> {
        let popup = self.mention.popup.as_ref()?;
        let token = self.current_mention_token()?;
        if token.kind != popup.kind {
            return None;
        }
        let matches = match popup.kind {
            MentionKind::File => {
                let files = self.mention.file_cache.as_deref().unwrap_or(&[]);
                file_matches(files, &popup.query)
            }
            MentionKind::Skill => skill_matches(&self.mention.skills, &popup.query),
        };
        if matches.is_empty() {
            return None;
        }
        let selection = popup.selection.min(matches.len() - 1);
        Some((popup.kind, matches, selection))
    }
}

/// Maximum rows shown in a mention popup.
pub(super) const MAX_VISIBLE_MENTIONS: usize = 12;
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
}

/// A pre-rendered candidate kept in the skill cache.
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
    let chars: Vec<char> = line.chars().collect();
    if col > chars.len() {
        return None;
    }
    // Cursor must sit at the end of the token, not inside it.
    if col < chars.len() && is_token_char(chars[col]) {
        return None;
    }
    let mut start = col;
    while start > 0 && is_token_char(chars[start - 1]) {
        start -= 1;
    }
    if start == 0 {
        return None;
    }
    let kind = match chars[start - 1] {
        '@' => MentionKind::File,
        '$' => MentionKind::Skill,
        _ => return None,
    };
    // The sigil must begin a word (start-of-line or after whitespace).
    if start >= 2 && !chars[start - 2].is_whitespace() {
        return None;
    }
    let query: String = chars[start..col].iter().collect();
    // Skill names never contain path separators; bail so `$a/b` does not open a
    // skill popup that can never match.
    if kind == MentionKind::Skill && query.contains('/') {
        return None;
    }
    Some(MentionToken { kind, query })
}

/// Build the skill cache from a catalog. Skills are offered regardless of their
/// enabled state because a direct `$name` invocation activates them per turn.
pub(super) use matching::{
    file_matches, mention_menu, mention_menu_height, skill_candidates, skill_matches,
    walk_workspace_files,
};
