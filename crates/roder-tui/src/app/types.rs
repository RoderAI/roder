use super::*;

#[derive(Debug, Clone, Eq, PartialEq)]
pub(in crate::app) struct FileCompletionItem {
    pub(in crate::app) path: String,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(in crate::app) enum InlineCompletionKind {
    File,
    Skill,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(in crate::app) enum InlineCompletionItem {
    File(FileCompletionItem),
    Skill(Box<SkillDescriptor>),
}

impl InlineCompletionItem {
    pub(in crate::app) fn insertion_text(&self) -> String {
        match self {
            Self::File(item) => format!("@{} ", item.path),
            Self::Skill(skill) => format!("${} ", skill.name),
        }
    }
}

/// After the event broadcast channel drops events (`Lagged`) while a turn is
/// active, the TUI may never see that turn's completion event. If no further
/// events arrive for this long, assume the completion was dropped and recover
/// the "working" UI locally. Kept generous so a genuinely long-running but
/// briefly-quiet turn is not clobbered.
pub(in crate::app) const STUCK_TURN_RECOVERY_TIMEOUT: Duration = Duration::from_secs(30);

/// Input poll timeout used when the UI is idle (no active turn, streaming, or
/// voice activity). Long enough to stop the event loop from repainting at the
/// status-animation cadence while idle, short enough that unsolicited backend
/// events are still surfaced promptly.
pub(in crate::app) const IDLE_POLL_TIMEOUT: Duration = Duration::from_millis(250);

pub(in crate::app) const TOP_STATUS_ANIMATION_FPS: u64 = 6;

pub(in crate::app) const WORKING_SHEEN_LOOP_FRAMES: u64 = TOP_STATUS_ANIMATION_FPS;

pub(in crate::app) const WORKING_SHEEN_ACTIVE_FRAMES: u64 =
    (TOP_STATUS_ANIMATION_FPS * 2).div_ceil(3);

pub(in crate::app) const WORKING_SHEEN_WIDTH: usize = 3;

pub(in crate::app) const MAX_VISIBLE_SLASH_COMMANDS: usize = 20;

/// Reminder prepended to swarm-mode prompts so the model reaches for the
/// `agent_swarm` fanout tool when a task splits into many similar subtasks.
pub(in crate::app) const AGENT_SWARM_REMINDER: &str =
    roder_api::subagents::AGENT_SWARM_MODE_REMINDER;

/// One-shot ultra reminder for `/ultra <prompt>`. Persistent ultra mode injects
/// proactive multi-agent policy server-side instead.
pub(in crate::app) const ULTRA_MODE_REMINDER: &str = roder_api::subagents::ULTRA_MODE_REMINDER;

pub(in crate::app) const MAX_VISIBLE_INLINE_COMPLETIONS: usize = 12;

pub(in crate::app) const MAX_FILE_COMPLETION_CACHE: usize = 1_000;

pub(in crate::app) const RESUME_VISIBLE_TAIL_ITEMS: usize = 160;

pub(in crate::app) const RESUME_OLDER_BATCH_ITEMS: usize = 120;

pub(in crate::app) const COPIED_HELPER_LABEL: &str = "Copied to clipboard";

pub(in crate::app) const COPIED_HELPER_DURATION: Duration = Duration::from_secs(2);

#[derive(Clone, Default)]
pub struct TuiRunOptions {
    pub transcript_recorder: Option<TranscriptRecorder>,
    pub record_ui_frames: bool,
    /// A workspace daemon owns the active turn beyond this client's lifetime.
    pub detach_on_exit: bool,
}

#[derive(Clone)]
pub(in crate::app) struct OptionalInputRecorder {
    pub(in crate::app) recorder: Option<TranscriptRecorder>,
}

impl TuiInputRecorder for OptionalInputRecorder {
    fn record_input(&mut self, input: roder_api_transcript::RecordedUiInput) -> anyhow::Result<()> {
        let Some(recorder) = &self.recorder else {
            return Ok(());
        };
        let (seq, at_ms) = recorder.next_seq_at_ms();
        recorder.push(ApiTranscriptRecord::UiInput {
            seq,
            at_ms,
            event: input,
        })
    }
}

pub(in crate::app) fn should_handle_key_event(key: KeyEvent) -> bool {
    matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(in crate::app) enum PromptAttachment {
    File(PathBuf),
    Inline(InputImage),
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(in crate::app) struct ImageAttachmentRemoveButton {
    pub(in crate::app) index: usize,
    pub(in crate::app) area: Rect,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(in crate::app) enum QueuedPromptAction {
    /// Choose the row, then drag it or use the arrow keys.
    Pick,
    MoveUp,
    MoveDown,
    Edit,
    Steer,
    Delete,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(in crate::app) struct QueuedPromptButton {
    pub(in crate::app) index: usize,
    pub(in crate::app) action: QueuedPromptAction,
    pub(in crate::app) area: Rect,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(in crate::app) struct SelectionPoint {
    pub(in crate::app) row: u16,
    pub(in crate::app) column: u16,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(in crate::app) struct MouseSelection {
    pub(in crate::app) anchor: SelectionPoint,
    pub(in crate::app) cursor: SelectionPoint,
    pub(in crate::app) dragging: bool,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(in crate::app) struct CopiedHelper {
    pub(in crate::app) shown_at: Instant,
}

impl CopiedHelper {
    pub(in crate::app) fn visible(self, now: Instant) -> bool {
        now.duration_since(self.shown_at) < COPIED_HELPER_DURATION
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(in crate::app) struct SelectableLine {
    pub(in crate::app) row: u16,
    pub(in crate::app) text: String,
}

impl PromptAttachment {
    pub(in crate::app) fn new(path: PathBuf) -> Self {
        Self::File(path)
    }

    pub(in crate::app) fn path(&self) -> Option<&Path> {
        match self {
            Self::File(path) => Some(path),
            Self::Inline(_) => None,
        }
    }

    pub(in crate::app) fn is_image(&self) -> bool {
        self.path().is_none_or(super::prompt_queue::is_image_path)
    }

    pub(in crate::app) fn label(&self) -> String {
        match self.path() {
            Some(path) => path
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_string)
                .unwrap_or_else(|| path.display().to_string()),
            None => "Saved image".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(in crate::app) enum WorkingSpinner {
    Dots,
    Line,
    Arc,
    Pulse,
}

impl WorkingSpinner {
    pub(in crate::app) fn all() -> &'static [Self] {
        &[Self::Dots, Self::Line, Self::Arc, Self::Pulse]
    }

    pub(in crate::app) fn id(self) -> &'static str {
        match self {
            Self::Dots => "dots",
            Self::Line => "line",
            Self::Arc => "arc",
            Self::Pulse => "pulse",
        }
    }

    pub(in crate::app) fn label(self) -> &'static str {
        match self {
            Self::Dots => "Dots",
            Self::Line => "Line",
            Self::Arc => "Arc",
            Self::Pulse => "Pulse",
        }
    }

    pub(in crate::app) fn frames(self) -> &'static [&'static str] {
        match self {
            Self::Dots => &[".", "..", "...", " ..", "  .", "   "],
            Self::Line => &["-", "\\", "|", "/"],
            Self::Arc => &["(", "(.", "(.)", ".)", ")", " "],
            Self::Pulse => &[".", "o", "O", "o"],
        }
    }

    pub(in crate::app) fn from_config(config: Option<&str>) -> Self {
        config
            .and_then(|value| {
                Self::all()
                    .iter()
                    .copied()
                    .find(|spinner| spinner.id() == value)
            })
            .unwrap_or(Self::Dots)
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(in crate::app) enum ConfirmChoice {
    Yes,
    No,
}

/// Whether `mode` gates every side-effecting tool behind an individual
/// approval, which would stall a swarm fan-out because each child blocks on its
/// own approval. `Default` prompts per tool. `AcceptAll` and `Bypass` let children run unattended.
pub(in crate::app) fn policy_mode_gates_swarm(mode: PolicyMode) -> bool {
    matches!(mode, PolicyMode::Default)
}

/// The non-gating policy mode to recommend when entering swarm mode from a
/// gating mode. `AcceptAll` is the least drastic: it auto-approves tools while
/// keeping the rest of the runtime's guardrails intact.
pub(in crate::app) fn swarm_policy_switch_target(_from: PolicyMode) -> PolicyMode {
    PolicyMode::AcceptAll
}

pub(in crate::app) fn is_policy_mode_shortcut_key(key: KeyEvent) -> bool {
    is_policy_mode_shortcut_key_in(&crate::keymap::Keymap::default(), key)
}

pub(in crate::app) fn is_policy_mode_shortcut_key_in(
    keymap: &crate::keymap::Keymap,
    key: KeyEvent,
) -> bool {
    keymap.matches(crate::keymap::Action::CycleMode, key)
        || (key.code == KeyCode::Tab
            && key.modifiers.contains(KeyModifiers::SHIFT)
            && keymap
                .bindings_for(crate::keymap::Action::CycleMode)
                .iter()
                .any(|binding| {
                    binding.matches(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT))
                }))
}

pub(in crate::app) fn is_plan_panel_toggle_key(key: KeyEvent) -> bool {
    key.code == KeyCode::Char('t') && key.modifiers.contains(KeyModifiers::CONTROL)
}

pub(in crate::app) fn is_raw_tool_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
}

pub(in crate::app) fn confirm_dialog_allows_policy_switch(state: &ConfirmDialogState) -> bool {
    matches!(state.dialog, ConfirmDialog::ToolApproval { .. })
}

pub(in crate::app) fn tool_approval_dialog_matches(
    state: &ConfirmDialogState,
    approval_id: &str,
) -> bool {
    matches!(
        &state.dialog,
        ConfirmDialog::ToolApproval {
            approval_id: current,
            ..
        } if current == approval_id
    )
}

pub(in crate::app) fn is_dialog_menu_previous_key(key: KeyEvent) -> bool {
    key.code == KeyCode::Up
        || (key.code == KeyCode::Char('k') && key.modifiers.contains(KeyModifiers::CONTROL))
}

pub(in crate::app) fn is_dialog_menu_next_key(key: KeyEvent) -> bool {
    key.code == KeyCode::Down
        || (key.code == KeyCode::Char('j') && key.modifiers.contains(KeyModifiers::CONTROL))
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(in crate::app) enum ActiveTurnPromptShortcut {
    Queue,
}

pub(in crate::app) fn active_turn_prompt_shortcut(
    key: KeyEvent,
    has_prepared_prompt: bool,
) -> Option<ActiveTurnPromptShortcut> {
    if !has_prepared_prompt {
        return None;
    }
    match key.code {
        KeyCode::Tab if key.modifiers == KeyModifiers::NONE => {
            Some(ActiveTurnPromptShortcut::Queue)
        }
        _ => None,
    }
}

pub(in crate::app) fn composer_queue_key(key: KeyEvent, has_prepared_prompt: bool) -> bool {
    has_prepared_prompt && key.modifiers == KeyModifiers::NONE && key.code == KeyCode::Tab
}

pub(in crate::app) fn format_working_elapsed(duration: Duration) -> String {
    let total_seconds = duration.as_secs();
    let hours = total_seconds / 3_600;
    let minutes = (total_seconds % 3_600) / 60;
    let seconds = total_seconds % 60;

    if hours > 0 {
        format!("{hours}h {minutes}m {seconds}s")
    } else if minutes > 0 {
        format!("{minutes}m {seconds}s")
    } else {
        format!("{seconds}s")
    }
}

pub(in crate::app) fn working_status_label(compaction_active: bool) -> &'static str {
    if compaction_active {
        "Compacting context"
    } else {
        "Working"
    }
}

pub(in crate::app) fn working_status_spans(
    status: &str,
    frame: u64,
    theme: Theme,
) -> Vec<Span<'static>> {
    let Some(sheen_index) = working_sheen_index(status, frame) else {
        return vec![Span::styled(status.to_string(), theme.working())];
    };
    split_text_with_sheen(status, sheen_index, theme.working(), theme.working_sheen())
}

pub(in crate::app) fn working_sheen_index(status: &str, frame: u64) -> Option<usize> {
    let len = status.chars().count();
    if len == 0 || WORKING_SHEEN_ACTIVE_FRAMES == 0 {
        return None;
    }
    let loop_frame = frame % WORKING_SHEEN_LOOP_FRAMES;
    if loop_frame >= WORKING_SHEEN_ACTIVE_FRAMES {
        return None;
    }
    Some(((loop_frame * len as u64) / WORKING_SHEEN_ACTIVE_FRAMES).min(len as u64 - 1) as usize)
}

pub(in crate::app) fn split_text_with_sheen(
    text: &str,
    sheen_center: usize,
    base_style: Style,
    highlight_style: Style,
) -> Vec<Span<'static>> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut current = String::new();
    let mut current_style = base_style;

    for (index, ch) in text.chars().enumerate() {
        let distance = index.abs_diff(sheen_center);
        let style = if distance < WORKING_SHEEN_WIDTH {
            highlight_style
        } else {
            base_style
        };
        if style == current_style {
            current.push(ch);
        } else {
            if !current.is_empty() {
                spans.push(Span::styled(std::mem::take(&mut current), current_style));
            }
            current_style = style;
            current.push(ch);
        }
    }

    if !current.is_empty() {
        spans.push(Span::styled(current, current_style));
    }
    spans
}
