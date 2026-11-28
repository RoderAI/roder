use std::{collections::BTreeMap, str::FromStr};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Action {
    ExpandToolCall,
    CollapseToolCall,
    OpenUrl,
    OpenFileRef,
    FoldMessage,
    CopySelection,
    PasteToComposer,
    ApproveHunk,
    RejectHunk,
    OpenPalette,
    CycleMode,
    FocusNextRegion,
    FocusPreviousRegion,
    ScrollTranscript,
    ScrollPalette,
    ScrollDiff,
    ScrollMonitor,
    OpenWorkflows,
    ApproveWorkflow,
    DenyWorkflow,
    PauseWorkflow,
    StopWorkflow,
    SaveWorkflow,
    RestartWorkflowAgent,
}

impl Action {
    pub fn id(self) -> &'static str {
        match self {
            Self::ExpandToolCall => "tool_call/expand",
            Self::CollapseToolCall => "tool_call/collapse",
            Self::OpenUrl => "url/open",
            Self::OpenFileRef => "file_ref/open",
            Self::FoldMessage => "message/fold",
            Self::CopySelection => "selection/copy",
            Self::PasteToComposer => "selection/paste_to_composer",
            Self::ApproveHunk => "diff/approve_hunk",
            Self::RejectHunk => "diff/reject_hunk",
            Self::OpenPalette => "palette/open",
            Self::CycleMode => "mode/cycle",
            Self::FocusNextRegion => "region/focus_next",
            Self::FocusPreviousRegion => "region/focus_previous",
            Self::ScrollTranscript => "scroll/transcript",
            Self::ScrollPalette => "scroll/palette",
            Self::ScrollDiff => "scroll/diff",
            Self::ScrollMonitor => "scroll/monitor",
            Self::OpenWorkflows => "workflow/open",
            Self::ApproveWorkflow => "workflow/approve",
            Self::DenyWorkflow => "workflow/deny",
            Self::PauseWorkflow => "workflow/pause",
            Self::StopWorkflow => "workflow/stop",
            Self::SaveWorkflow => "workflow/save",
            Self::RestartWorkflowAgent => "workflow/restart_agent",
        }
    }

    pub fn all() -> &'static [Action] {
        &[
            Self::ExpandToolCall,
            Self::CollapseToolCall,
            Self::OpenUrl,
            Self::OpenFileRef,
            Self::FoldMessage,
            Self::CopySelection,
            Self::PasteToComposer,
            Self::ApproveHunk,
            Self::RejectHunk,
            Self::OpenPalette,
            Self::CycleMode,
            Self::FocusNextRegion,
            Self::FocusPreviousRegion,
            Self::ScrollTranscript,
            Self::ScrollPalette,
            Self::ScrollDiff,
            Self::ScrollMonitor,
            Self::OpenWorkflows,
            Self::ApproveWorkflow,
            Self::DenyWorkflow,
            Self::PauseWorkflow,
            Self::StopWorkflow,
            Self::SaveWorkflow,
            Self::RestartWorkflowAgent,
        ]
    }

    pub fn mouse_dispatchable() -> &'static [Action] {
        Self::all()
    }

    pub fn keyboard_dispatchable() -> &'static [Action] {
        Self::all()
    }

    /// Actions whose bindings drive live key handling and can be overridden
    /// with `[tui.keymap]`. Other actions are context-specific and keep their
    /// built-in keys.
    pub fn rebindable() -> &'static [Action] {
        &[Self::OpenPalette, Self::CycleMode]
    }
}

impl FromStr for Action {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Action::all()
            .iter()
            .copied()
            .find(|action| action.id() == value || format!("{action:?}") == value)
            .ok_or_else(|| format!("unknown keymap action {value:?}"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyBinding {
    pub key: String,
}

impl KeyBinding {
    pub fn new(key: impl Into<String>) -> Self {
        Self { key: key.into() }
    }

    /// Whether this binding (for example `ctrl+k`, `shift+tab`, `f2`, `esc`)
    /// matches a key event. Non-key bindings such as `wheel` never match.
    pub fn matches(&self, event: KeyEvent) -> bool {
        parse_key(&self.key)
            .is_some_and(|(code, modifiers)| key_event_matches(event, code, modifiers))
    }
}

/// Parse a binding such as `ctrl+shift+k` into a key code and modifiers.
pub fn parse_key(spec: &str) -> Option<(KeyCode, KeyModifiers)> {
    let spec = spec.trim().to_ascii_lowercase();
    let mut parts: Vec<&str> = spec.split('+').map(str::trim).collect();
    // A trailing "+" (e.g. "ctrl++") binds the plus key itself.
    if spec.ends_with("++") {
        parts.retain(|part| !part.is_empty());
        parts.push("+");
    }
    let key = parts.pop().filter(|key| !key.is_empty())?;
    let mut modifiers = KeyModifiers::NONE;
    for part in parts {
        modifiers |= match part {
            "ctrl" | "control" => KeyModifiers::CONTROL,
            "shift" => KeyModifiers::SHIFT,
            "alt" | "option" | "meta" => KeyModifiers::ALT,
            _ => return None,
        };
    }
    let code = match key {
        "enter" | "return" => KeyCode::Enter,
        "esc" | "escape" => KeyCode::Esc,
        "tab" if modifiers.contains(KeyModifiers::SHIFT) => KeyCode::BackTab,
        "tab" => KeyCode::Tab,
        "backtab" => KeyCode::BackTab,
        "space" => KeyCode::Char(' '),
        "backspace" => KeyCode::Backspace,
        "delete" | "del" => KeyCode::Delete,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "pageup" => KeyCode::PageUp,
        "pagedown" => KeyCode::PageDown,
        other if other.len() > 1 && other.starts_with('f') => {
            KeyCode::F(other[1..].parse().ok().filter(|n| (1..=24).contains(n))?)
        }
        other => {
            let mut chars = other.chars();
            let c = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            KeyCode::Char(c)
        }
    };
    Some((code, modifiers))
}

fn key_event_matches(event: KeyEvent, code: KeyCode, modifiers: KeyModifiers) -> bool {
    let relevant = KeyModifiers::CONTROL | KeyModifiers::SHIFT | KeyModifiers::ALT;
    let mut event_modifiers = event.modifiers & relevant;
    let mut wanted = modifiers;
    match (event.code, code) {
        // Terminals report shift+tab as BackTab with or without SHIFT.
        (KeyCode::BackTab, KeyCode::BackTab) => {
            event_modifiers.remove(KeyModifiers::SHIFT);
            wanted.remove(KeyModifiers::SHIFT);
        }
        // Letters: shift is already encoded in the character's case.
        (KeyCode::Char(a), KeyCode::Char(b)) => {
            event_modifiers.remove(KeyModifiers::SHIFT);
            wanted.remove(KeyModifiers::SHIFT);
            return a.eq_ignore_ascii_case(&b) && event_modifiers == wanted;
        }
        _ => {}
    }
    event.code == code && event_modifiers == wanted
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyBindingOverride {
    pub action: Action,
    pub keys: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keymap {
    bindings: BTreeMap<Action, Vec<KeyBinding>>,
}

impl Default for Keymap {
    fn default() -> Self {
        Self::with_defaults()
    }
}

impl Keymap {
    pub fn with_defaults() -> Self {
        let mut bindings = BTreeMap::<Action, Vec<KeyBinding>>::new();
        for (action, keys) in [
            (Action::ExpandToolCall, &["enter"][..]),
            (Action::CollapseToolCall, &["enter"][..]),
            (Action::OpenUrl, &["enter", "o"][..]),
            (Action::OpenFileRef, &["enter", "o"][..]),
            (Action::FoldMessage, &["enter"][..]),
            (Action::CopySelection, &["c"][..]),
            (Action::PasteToComposer, &["p"][..]),
            (Action::ApproveHunk, &["a"][..]),
            (Action::RejectHunk, &["r"][..]),
            (Action::OpenPalette, &["ctrl+k"][..]),
            (Action::CycleMode, &["shift+tab"][..]),
            (Action::FocusNextRegion, &["tab"][..]),
            (Action::FocusPreviousRegion, &["shift+tab"][..]),
            (Action::ScrollTranscript, &["wheel"][..]),
            (Action::ScrollPalette, &["wheel"][..]),
            (Action::ScrollDiff, &["wheel"][..]),
            (Action::ScrollMonitor, &["wheel"][..]),
            (Action::OpenWorkflows, &["/workflows"][..]),
            (Action::ApproveWorkflow, &["enter", "y"][..]),
            (Action::DenyWorkflow, &["esc", "n"][..]),
            (Action::PauseWorkflow, &["p"][..]),
            (Action::StopWorkflow, &["s"][..]),
            (Action::SaveWorkflow, &["v"][..]),
            (Action::RestartWorkflowAgent, &["x"][..]),
        ] {
            bindings.insert(
                action,
                keys.iter().map(|key| KeyBinding::new(*key)).collect(),
            );
        }
        Self { bindings }
    }

    pub fn with_overrides(
        mut self,
        overrides: impl IntoIterator<Item = KeyBindingOverride>,
    ) -> Self {
        for override_binding in overrides {
            self.bindings.insert(
                override_binding.action,
                override_binding
                    .keys
                    .into_iter()
                    .map(KeyBinding::new)
                    .collect(),
            );
        }
        self
    }

    pub fn bindings_for(&self, action: Action) -> &[KeyBinding] {
        self.bindings.get(&action).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Whether any binding for `action` matches the key event.
    pub fn matches(&self, action: Action, event: KeyEvent) -> bool {
        self.bindings_for(action)
            .iter()
            .any(|binding| binding.matches(event))
    }

    /// Build a keymap from `[tui.keymap]` entries (`action id -> keys`).
    /// Returns warnings for unknown actions, actions that cannot be rebound
    /// yet, and keys that do not parse; those entries are ignored.
    pub fn from_config<'a>(
        entries: impl IntoIterator<Item = (&'a str, Vec<String>)>,
    ) -> (Self, Vec<String>) {
        let mut warnings = Vec::new();
        let mut overrides = Vec::new();
        for (id, keys) in entries {
            let Ok(action) = Action::from_str(id) else {
                warnings.push(format!("[tui.keymap] ignored unknown action {id:?}"));
                continue;
            };
            if !Action::rebindable().contains(&action) {
                warnings.push(format!(
                    "[tui.keymap] {id:?} cannot be rebound yet; rebindable actions: {}",
                    Action::rebindable()
                        .iter()
                        .map(|action| action.id())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
                continue;
            }
            let (valid, invalid): (Vec<_>, Vec<_>) =
                keys.into_iter().partition(|key| parse_key(key).is_some());
            for key in invalid {
                warnings.push(format!(
                    "[tui.keymap] ignored unrecognized key {key:?} for {id:?}"
                ));
            }
            if !valid.is_empty() {
                overrides.push(KeyBindingOverride {
                    action,
                    keys: valid,
                });
            }
        }
        (Self::default().with_overrides(overrides), warnings)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn action_ids_cover_interactive_intents_and_are_unique() {
        let ids = Action::all()
            .iter()
            .map(|action| action.id())
            .collect::<BTreeSet<_>>();

        assert_eq!(ids.len(), Action::all().len());
        for required in [
            "tool_call/expand",
            "tool_call/collapse",
            "url/open",
            "file_ref/open",
            "message/fold",
            "selection/copy",
            "selection/paste_to_composer",
            "diff/approve_hunk",
            "diff/reject_hunk",
            "palette/open",
            "mode/cycle",
            "region/focus_next",
            "region/focus_previous",
            "workflow/open",
            "workflow/approve",
            "workflow/deny",
            "workflow/restart_agent",
        ] {
            assert!(ids.contains(required), "missing action id {required}");
        }
    }

    #[test]
    fn default_keymap_covers_every_action() {
        let keymap = Keymap::default();

        for action in Action::all() {
            assert!(
                !keymap.bindings_for(*action).is_empty(),
                "missing binding for {}",
                action.id()
            );
        }
    }

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn default_shortcuts_match_live_keys() {
        let keymap = Keymap::default();
        assert!(keymap.matches(
            Action::OpenPalette,
            key(KeyCode::Char('k'), KeyModifiers::CONTROL)
        ));
        assert!(!keymap.matches(
            Action::OpenPalette,
            key(KeyCode::Char('p'), KeyModifiers::CONTROL)
        ));
        assert!(keymap.matches(
            Action::CycleMode,
            key(KeyCode::BackTab, KeyModifiers::SHIFT)
        ));
        assert!(keymap.matches(Action::CycleMode, key(KeyCode::BackTab, KeyModifiers::NONE)));
        assert!(!keymap.matches(Action::CycleMode, key(KeyCode::Tab, KeyModifiers::NONE)));
    }

    #[test]
    fn parses_modifiers_named_keys_and_function_keys() {
        assert_eq!(
            parse_key("Ctrl+Shift+K"),
            Some((
                KeyCode::Char('k'),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT
            ))
        );
        assert_eq!(
            parse_key("alt+enter"),
            Some((KeyCode::Enter, KeyModifiers::ALT))
        );
        assert_eq!(parse_key("f2"), Some((KeyCode::F(2), KeyModifiers::NONE)));
        assert_eq!(parse_key("wheel"), None);
        assert_eq!(parse_key("hyper+k"), None);
    }

    #[test]
    fn config_overrides_rebindable_actions_and_reports_the_rest() {
        let (keymap, warnings) = Keymap::from_config([
            (
                "palette/open",
                vec!["ctrl+o".to_string(), "bogus-key".to_string()],
            ),
            ("workflow/pause", vec!["z".to_string()]),
            ("not/an_action", vec!["x".to_string()]),
        ]);
        assert!(keymap.matches(
            Action::OpenPalette,
            key(KeyCode::Char('o'), KeyModifiers::CONTROL)
        ));
        assert!(!keymap.matches(
            Action::OpenPalette,
            key(KeyCode::Char('k'), KeyModifiers::CONTROL)
        ));
        assert_eq!(warnings.len(), 3, "{warnings:?}");
        assert_eq!(
            keymap.bindings_for(Action::PauseWorkflow),
            &[KeyBinding::new("p")]
        );
    }

    #[test]
    fn keymap_overrides_replace_default_bindings() {
        let keymap = Keymap::default().with_overrides([KeyBindingOverride {
            action: Action::OpenPalette,
            keys: vec!["ctrl+k".to_string()],
        }]);

        assert_eq!(
            keymap.bindings_for(Action::OpenPalette),
            &[KeyBinding::new("ctrl+k")]
        );
    }
}
