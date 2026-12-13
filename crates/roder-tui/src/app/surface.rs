//! Frame and input boundary shared by terminal and native window hosts.
use std::sync::{Arc, mpsc};
use std::time::Duration;

use crossterm::event::Event;

use tokio::sync::watch;

use super::{CrosstermInputSource, TerminalSession, TuiInputSource};

#[derive(Clone, Default, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "view", rename_all = "camelCase")]
pub enum NativeTabLocation {
    #[default]
    Thread,
    Team {
        team_id: String,
        member_id: String,
    },
    Roadmap {
        path: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeDictation {
    Idle,
    Recording,
    Transcribing,
}

pub struct NativeViewState {
    pub branch: Option<String>,
    pub remote_workspace: Option<String>,
    pub location: NativeTabLocation,
    pub thread_id: String,
    pub session_thread_id: String,
    pub backend: String,
    pub messages: Vec<NativeMessage>,
    pub composer: String,
    pub selection: Option<((usize, usize), (usize, usize))>,
    pub cursor: (usize, usize),
    pub working: bool,
    pub active_turn: Option<String>,
    pub status: String,
    pub reasoning: String,
    pub model_switch_pending: bool,
    pub model_label: String,
    pub reasoning_options: Vec<String>,
    pub mode: String,
    pub tokens: u64,
    pub suggestions: Vec<String>,
    pub selected_suggestion: usize,
    pub plan_steps: Vec<String>,
    pub plan_count: usize,
    pub widgets: Vec<String>,
    pub queued: Vec<(u64, String)>,
    pub older_history: bool,
    pub loaded_history_items: usize,
    pub mentions: Vec<(String, String)>,
    pub dictation: NativeDictation,
    pub goal: Option<String>,
    pub team: Vec<(String, String, bool)>,
    pub events: Vec<String>,
    pub panel: Option<super::native_panel::NativePanel>,
    pub text: ratatui::style::Color,
    pub attachments: Vec<(String, Option<std::path::PathBuf>, bool)>,
    pub dialog_bg: ratatui::style::Color,
    pub border: ratatui::style::Color,
    pub selection_bg: ratatui::style::Color,
    pub selection_fg: ratatui::style::Color,
    pub muted: ratatui::style::Color,
    pub user_background: ratatui::style::Color,
    pub custom_theme: bool,
    pub title: String,
    pub model: String,
    pub accent: ratatui::style::Color,
    pub background: Option<ratatui::style::Color>,
    pub palette: Option<NativePalette>,
}

#[derive(PartialEq, Eq)]
pub struct NativeMessage {
    pub tools: Vec<NativeToolCall>,
    pub images: Vec<std::path::PathBuf>,
    pub color: ratatui::style::Color,
    pub role: &'static str,
    pub text: String,
    pub detail: Option<String>,
}

#[derive(PartialEq, Eq)]
pub struct NativeToolCall {
    pub id: String,
    /// Original tool identifier, before display formatting removes MCP namespace boundaries.
    pub name: String,
    pub title: String,
    pub subject: String,
    pub input: String,
    pub output: String,
    pub status: super::ToolTimelineStatus,
    pub color: ratatui::style::Color,
    pub shell: bool,
    pub diff: Vec<(String, ratatui::style::Color)>,
}

pub struct NativePalette {
    pub query: String,
    pub filter: Option<String>,
    pub picker: Option<&'static str>,
    pub checked: Vec<usize>,
    pub empty_message: &'static str,
    pub sources: Vec<(String, String)>,
    pub entries: Vec<(String, crate::palette::PaletteItem)>,
    pub selected: usize,
}

impl NativeViewState {
    pub fn composer_picker(&self) -> Option<&'static str> {
        self.palette.as_ref()?.picker
    }
}

impl<C: super::AppClient> super::TuiApp<C> {
    pub(super) fn publish_switching_model(&self, host: &mut NativeSurface) {
        let mut frame = self.native_view_state();
        frame.model_switch_pending = true;
        frame.panel = None;
        host.publish(frame);
    }

    pub(super) fn native_view_state(&self) -> NativeViewState {
        let palette = (self.show_palette
            && self.confirm_dialog.is_none()
            && self.user_input_dialog.is_none()
            && self.tool_detail_modal.is_none())
        .then(|| {
            let sources = self
                .palette_entries
                .iter()
                .map(|e| (e.source_id.clone(), e.source_label.clone()))
                .collect::<std::collections::BTreeSet<_>>();
            let matches = self.palette_matches();
            NativePalette {
                query: self.palette_query.clone(),
                filter: self.palette_source_filter.clone(),
                picker: self.native_models.picker,
                checked: matches
                    .iter()
                    .enumerate()
                    .filter_map(|(i, m)| self.native_entry_active(&m.entry.action).then_some(i))
                    .collect(),
                empty_message: if self.native_model_picker_open() && self.native_models.loading {
                    "Loading models..."
                } else if self.native_model_picker_open() && self.native_models.load_failed {
                    "Could not load models. Reopen the picker to try again."
                } else if self.native_models.picker == Some("effort") {
                    "Model manages reasoning"
                } else {
                    "No matching entries"
                },
                sources: sources.into_iter().collect(),
                entries: matches
                    .into_iter()
                    .map(|m| (m.entry.source_id.clone(), m.entry.item.clone()))
                    .collect(),
                selected: self.palette_state.selected().unwrap_or(0),
            }
        });
        let (model_label, reasoning, reasoning_options) = self.native_model_details();
        NativeViewState {
            branch: None,
            remote_workspace: self.ssh_workspace.clone(),
            location: if let Some(roadmap) = &self.roadmap_mode {
                NativeTabLocation::Roadmap {
                    path: roadmap.selected_plan.clone(),
                }
            } else {
                self.team_ui.native_location().unwrap_or_default()
            },
            thread_id: self.focused_thread_id().into(),
            session_thread_id: self.thread_id.clone(),
            backend: self.agent_backend.id().into(),
            messages: self.timeline.native_messages(self.theme),
            composer: super::composer_text(&self.composer),
            selection: self.composer.selection_range(),
            cursor: self.composer.cursor(),
            status: if self.compaction_active {
                "Compacting context".into()
            } else if let Some(label) = &self.working_status_override {
                label.clone()
            } else {
                match self.progress.desired() {
                    super::TerminalProgress::Paused(super::WaitKind::Question) => "Awaiting answer",
                    super::TerminalProgress::Paused(super::WaitKind::Permission) => {
                        "Awaiting approval"
                    }
                    super::TerminalProgress::Error => "Turn failed",
                    super::TerminalProgress::Working => "Working",
                    _ if !self.pending_turn_requests.is_empty() => "Starting",
                    _ => "Ready",
                }
                .into()
            },
            active_turn: self.active_turn_id.clone(),
            working: self.active_turn_id.is_some() || !self.pending_turn_requests.is_empty(),
            reasoning,
            model_label,
            reasoning_options,
            model_switch_pending: false,
            mode: super::pretty_policy_mode_label(self.policy_mode).into(),
            tokens: self.thread_tokens,
            suggestions: self
                .slash_command_matches()
                .unwrap_or_default()
                .into_iter()
                .map(|c| c.name.clone())
                .collect(),
            selected_suggestion: self.slash_command_selection,
            plan_steps: self.plan_panel.native_steps(),
            plan_count: self.plan_panel.len(),
            widgets: self
                .backend_ui
                .native_widgets()
                .into_iter()
                .chain(self.backend_queue_label())
                .collect(),
            queued: if self.remote_panel.is_attached() {
                self.desktop_queue.rows.clone()
            } else {
                self.visible_queued_prompts()
                    .map(|(_, p)| (p.client_id, p.display.clone()))
                    .collect()
            },
            team: self.team_ui.native_members(),
            dictation: self.voice.dictation(),
            older_history: self.resume_history.has_older_items(),
            loaded_history_items: self.resume_history.loaded_items,
            goal: self.current_goal.as_ref().map(|g| {
                format!(
                    "{:?} goal · {} · {} tokens used",
                    g.status, g.objective, g.tokens_used
                )
            }),
            mentions: self
                .mention_matches()
                .map(|(_, items, _)| items.into_iter().map(|m| (m.insert, m.title)).collect())
                .unwrap_or_default(),
            events: if self.show_event_log {
                self.events.clone()
            } else {
                Vec::new()
            },
            panel: self.native_panel(),
            text: self.theme.text,
            attachments: self
                .image_attachments
                .iter()
                .map(|a| {
                    (
                        a.label(),
                        a.path().map(std::path::Path::to_path_buf),
                        a.is_image(),
                    )
                })
                .collect(),
            dialog_bg: self.theme.dialog_bg,
            border: self.theme.border,
            selection_bg: self.theme.selection_bg,
            selection_fg: self.theme.selection_fg,
            muted: self.theme.muted,
            user_background: self.theme.user_message_bg,
            custom_theme: self
                .active_theme_id
                .as_deref()
                .is_some_and(|id| id != "default"),
            title: self
                .thread_title
                .clone()
                .unwrap_or_else(|| "New thread".into()),
            model: self.model.clone(),
            accent: self.theme.accent,
            background: self.theme.body_background,
            palette,
        }
    }
}

pub struct NativeSurface {
    pub branch: Option<String>,
    cols: u16,
    frames: watch::Sender<Option<Arc<NativeViewState>>>,
    input: mpsc::Receiver<NativeInput>,
}

#[derive(Clone, Copy)]
pub enum NativeQueueAction {
    Edit,
    Remove,
    Steer,
}

pub enum NativeInput {
    ToggleDictation,
    CancelDictation,
    Event(Event),
    PanelAction {
        request_id: Option<String>,
        title: String,
        label: String,
        index: usize,
    },
    PositionComposer {
        thread: String,
        line: usize,
        column: usize,
        extend: bool,
    },
    TeamMember(String),
    MoreHistory,
    OpenTool(String),
    Mention(String),
    Queue(u64, NativeQueueAction),
    Models,
    ClosePicker,
    Effort,
    Permissions,
    SteerComposer(String),
    QueueComposer,
    RestoreDraft {
        paths: Vec<std::path::PathBuf>,
        thread: String,
        text: String,
    },
    SelectComposer,
    AttachFiles(Vec<std::path::PathBuf>),
    RemoveAttachment(usize, String),
    Suggestion(String),
    Threads,
    Commands,
    Filter(Option<String>),
    Select {
        source: String,
        id: String,
    },
}

pub struct NativeWindowPort {
    pub frames: watch::Receiver<Option<Arc<NativeViewState>>>,
    pub input: mpsc::Sender<NativeInput>,
}

impl NativeSurface {
    pub(super) fn publish(&mut self, mut state: NativeViewState) {
        state.branch.clone_from(&self.branch);
        self.frames.send_replace(Some(Arc::new(state)));
    }
    pub fn new() -> (Self, NativeWindowPort) {
        let (frames, view) = watch::channel(None);
        let (input, events) = mpsc::channel();
        (
            Self {
                branch: None,
                cols: 100,
                frames,
                input: events,
            },
            NativeWindowPort {
                frames: view,
                input,
            },
        )
    }
}

pub(super) enum Surface<'a> {
    Terminal(&'a mut TerminalSession),
    Native(&'a mut NativeSurface),
}

pub(super) enum Input {
    Native(NativeInput),
    Event(Event),
    Idle,
    Closed,
}

impl Surface<'_> {
    pub fn width(&mut self) -> anyhow::Result<u16> {
        Ok(match self {
            Self::Terminal(session) => session.terminal_mut().size()?.width,
            Self::Native(surface) => surface.cols,
        })
    }

    pub fn input(&mut self, timeout: Duration) -> anyhow::Result<Input> {
        Ok(match self {
            Self::Terminal(_) if CrosstermInputSource.poll(timeout)? => {
                Input::Event(CrosstermInputSource.read()?)
            }
            Self::Terminal(_) => Input::Idle,
            Self::Native(surface) => match surface.input.recv_timeout(timeout) {
                Ok(NativeInput::Event(event)) => {
                    if let Event::Resize(w, _) = event {
                        surface.cols = w.max(1);
                    }
                    Input::Event(event)
                }
                Ok(command) => Input::Native(command),
                Err(mpsc::RecvTimeoutError::Timeout) => Input::Idle,
                Err(mpsc::RecvTimeoutError::Disconnected) => Input::Closed,
            },
        })
    }
}
