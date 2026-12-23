//! Frame and input boundary shared by terminal and native window hosts.
mod history;
pub(in crate::app) use history::project;
mod input;
mod status;
pub use history::{
    NativeAutomation, NativeAutomationChange, NativeThread, NativeThreadAction,
    NativeThreadHistory, NativeThreadOutcome, NativeThreadRefresh,
};
pub use input::{NativeInput, NativeQueueAction};
pub(super) use status::WorkingStatus;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crossterm::event::Event;

use tokio::sync::{mpsc, watch};

use super::{CrosstermInputSource, TerminalSession, TuiInputSource, WaitKind};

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

/// A pending request from the session that needs a user response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeAttention {
    Approval,
    Question,
}

pub(super) fn checkout(thread: &roder_protocol::Thread) -> Option<PathBuf> {
    if thread.runner.is_some() {
        return None;
    }
    let path = thread
        .workspace_fork
        .as_ref()
        .map_or_else(|| PathBuf::from(&thread.cwd), |fork| fork.workspace.clone());
    path.is_absolute().then_some(path)
}

pub struct NativeViewState {
    pub checkout: Option<PathBuf>,
    pub branch: Option<String>,
    pub remote_workspace: Option<String>,
    pub location: NativeTabLocation,
    pub thread_id: String,
    pub session_thread_id: String,
    pub backend: String,
    pub messages: Arc<[Arc<NativeMessage>]>,
    pub composer: String,
    pub selection: Option<((usize, usize), (usize, usize))>,
    pub cursor: (usize, usize),
    pub working: bool,
    pub active_turn: Option<String>,
    /// Most recent successful turn in this session, including on resume.
    /// Kept across new turn starts so coalesced frames retain the completion.
    pub last_completed_turn: Option<String>,
    pub attention: Option<NativeAttention>,
    pub status: String,
    /// A live progress indicator, distinct from a turn paused for user input.
    pub status_running: bool,
    pub reasoning: String,
    pub signing_in: bool,
    pub model_switch_pending: bool,
    pub model_label: String,
    pub reasoning_options: Vec<String>,
    pub mode: String,
    pub tokens: u64,
    pub suggestions: Vec<String>,
    /// Selection in the visible mention or slash-command list.
    pub selected_suggestion: usize,
    pub plan_steps: Vec<super::PlanItem>,
    pub plan_expanded: bool,
    pub widgets: Vec<String>,
    pub queued: Vec<(u64, String)>,
    pub queue_edit: Option<u64>,
    pub queue_edit_uncertain: bool,
    /// First image per queued message. Paths are always local to this client.
    pub queued_previews: std::collections::HashMap<u64, PathBuf>,
    pub older_history: bool,
    pub loaded_history_items: usize,
    /// Persisted user and assistant messages, independent of tool rows and folding.
    pub history_messages: usize,
    pub loaded_history_messages: usize,
    /// Cumulative new display rows at the head, after filtering and grouping.
    pub prepended_rows: usize,
    pub history_loading: bool,
    pub history_error: Option<String>,
    /// Advances on every settled page, even if it contributed no visible rows.
    pub history_revision: u64,
    /// Insertion text and a two-line label (name, then detail).
    pub mentions: Vec<(String, String)>,
    pub dictation: NativeDictation,
    pub recording_info: Option<(u64, Option<[u8; 64]>)>,
    pub goal: Option<super::NativeGoal>,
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
    pub theme_id: Option<String>,
    pub title: String,
    pub model: String,
    pub accent: ratatui::style::Color,
    pub background: Option<ratatui::style::Color>,
    pub palette: Option<NativePalette>,
}

/// Restored turns can contain more than one user input, including steers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativePrompt {
    Submitted,
    Steer,
    Saved(Arc<str>),
}

/// A successful turn can have a final reply even when its saved duration is unknown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeCompletedReply {
    pub saved_turn: Option<Arc<str>>,
    pub elapsed: Option<std::time::Duration>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct NativeMessage {
    pub prompt: Option<NativePrompt>,
    pub completed_reply: Option<NativeCompletedReply>,
    pub tools: Vec<NativeToolCall>,
    pub images: Vec<std::path::PathBuf>,
    pub color: ratatui::style::Color,
    pub role: &'static str,
    pub text: String,
    pub detail: Option<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct NativeLivePatch {
    pub additions: usize,
    pub removals: usize,
    pub lines: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct NativeFileChange {
    pub path: String,
    pub written: bool,
    pub additions: usize,
    pub deletions: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub struct NativeToolCall {
    pub name: String,
    pub changes: Vec<NativeFileChange>,
    pub live_patch: Option<NativeLivePatch>,
    pub id: String,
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
    pub query_selected: bool,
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
    pub fn custom_theme(&self) -> bool {
        self.theme_id.as_deref().is_some_and(|id| id != "default")
    }

    pub fn composer_picker(&self) -> Option<&'static str> {
        self.palette.as_ref()?.picker
    }
}

impl<C: super::AppClient> super::TuiApp<C> {
    pub async fn run_native(
        &mut self,
        surface: &mut NativeSurface,
        options: super::TuiRunOptions,
    ) -> anyhow::Result<()> {
        super::modes::pin_flash_policy(&self.client, &self.thread_id).await?;
        self.flash = true;
        self.policy_mode = super::PolicyMode::Bypass;
        if let Some(dark) = surface.system_dark {
            self.follow_system_theme(dark);
        }
        let history = surface.serve_thread_history(self);
        let result = self.run_surface(Surface::Native(surface), options).await;
        if let Some(task) = history {
            // Stop the old client's history stream before a backend switch
            // reuses the same native window.
            task.abort();
            let _ = task.await;
        }
        result
    }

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
                query_selected: self.native_models.query_selected,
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
        let panel = self.native_panel();
        let mut mentions = Vec::new();
        let mut selected_suggestion = self.slash_command_selection;
        if palette.is_none()
            && panel.is_none()
            && let Some((kind, matches, selection)) = self.mention_matches()
        {
            selected_suggestion = selection;
            mentions = matches
                .iter()
                .map(|m| (m.insert.clone(), m.native_label(kind)))
                .collect();
        }
        let wait = self.pending_prompt_wait(None);
        let (status, status_running) = self.native_status(wait);
        let history = (self.focused_thread_id() == self.thread_id).then_some(&self.resume_history);
        let (messages, prepended_rows) = self.timeline.native_frame(self.theme);
        NativeViewState {
            checkout: self.thread_checkout.clone(),
            branch: None,
            remote_workspace: self.project.ssh_path().map(str::to_owned),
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
            messages,
            prepended_rows,
            composer: super::composer_text(&self.composer),
            selection: self.composer.selection_range(),
            cursor: self.composer.cursor(),
            status: status.into(),
            status_running,
            active_turn: self.active_turn_id.clone(),
            last_completed_turn: self.last_completed_turn.clone(),
            attention: wait.map(|kind| match kind {
                WaitKind::Permission => NativeAttention::Approval,
                WaitKind::Question => NativeAttention::Question,
            }),
            working: self.active_turn_id.is_some() || self.turn_request_pending(),
            reasoning,
            model_label,
            reasoning_options,
            signing_in: self.native_models.login.is_some(),
            model_switch_pending: false,
            mode: super::pretty_policy_mode_label(self.policy_mode).into(),
            tokens: self.thread_tokens,
            suggestions: if mentions.is_empty() && self.desktop_queue.editing().is_none() {
                self.slash_command_matches()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|c| c.name.clone())
                    .collect()
            } else {
                Vec::new()
            },
            selected_suggestion,
            plan_steps: self.plan_panel.native_steps().to_vec(),
            plan_expanded: self.plan_panel.is_visible(),
            widgets: self
                .backend_ui
                .native_widgets()
                .into_iter()
                .chain(self.backend_queue_label())
                .collect(),
            queue_edit: self.desktop_queue.editing(),
            queue_edit_uncertain: self.desktop_queue.edit_uncertain(),
            queued: if self.remote_panel.is_attached() {
                self.desktop_queue.rows.clone()
            } else {
                self.visible_queued_prompts()
                    .map(|(_, p)| (p.client_id, p.display.clone()))
                    .collect()
            },
            queued_previews: if self.remote_panel.is_attached() {
                self.desktop_queue.previews.clone()
            } else {
                self.visible_queued_prompts()
                    .filter_map(|(_, p)| Some((p.client_id, p.preview_paths.first()?.clone())))
                    .collect()
            },
            team: self.team_ui.native_members(),
            dictation: self.voice.dictation(),
            recording_info: self.voice.recording_info(),
            older_history: history.is_some_and(|history| history.has_older_items()),
            loaded_history_items: history.map_or(0, |history| history.loaded_items),
            history_messages: history.map_or(0, |_| self.thread_message_count),
            loaded_history_messages: history.map_or(0, |h| h.loaded_messages),
            history_loading: history.is_some_and(|history| history.pending.is_some()),
            history_error: history.and_then(|history| history.error.clone()),
            history_revision: self.resume_history.revision,
            goal: self
                .current_goal
                .as_ref()
                .filter(|goal| goal.thread_id == self.focused_thread_id())
                .cloned(),
            mentions,
            events: if self.show_event_log {
                self.events.clone()
            } else {
                Vec::new()
            },
            panel,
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
            theme_id: self.active_theme_id.clone(),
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
    pub local_codex: bool,
    /// Host rendering capabilities for native Roder turns, scoped to this surface.
    pub supports_a2ui: bool,
    pub system_dark: Option<bool>,
    pub(super) theme_before_preview: Option<(super::Theme, Option<String>)>,
    pub branch: Option<String>,
    local_project: Option<PathBuf>,
    history: history::ThreadHistory,
    cols: u16,
    frames: watch::Sender<Option<Arc<NativeViewState>>>,
    input: mpsc::UnboundedReceiver<NativeInput>,
    input_sender: mpsc::WeakUnboundedSender<NativeInput>,
}

pub struct NativeWindowPort {
    pub frames: watch::Receiver<Option<Arc<NativeViewState>>>,
    pub input: mpsc::UnboundedSender<NativeInput>,
}

impl NativeSurface {
    pub fn set_local_project(&mut self, path: PathBuf) {
        self.local_project = Some(path);
    }

    pub fn local_project(&self) -> Option<&Path> {
        self.local_project.as_deref()
    }

    pub(super) fn publish(&mut self, mut state: NativeViewState) {
        state.branch.clone_from(&self.branch);
        self.frames.send_replace(Some(Arc::new(state)));
    }
    pub fn new() -> (Self, NativeWindowPort) {
        let (frames, view) = watch::channel(None);
        let (input, events) = mpsc::unbounded_channel();
        (
            Self {
                local_codex: false,
                supports_a2ui: false,
                theme_before_preview: None,
                system_dark: None,
                branch: None,
                local_project: None,
                history: history::ThreadHistory::default(),
                cols: 100,
                frames,
                input: events,
                input_sender: input.downgrade(),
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

    pub async fn input(&mut self, timeout: Duration) -> anyhow::Result<Input> {
        Ok(match self {
            Self::Terminal(_) if CrosstermInputSource.poll(timeout)? => {
                Input::Event(CrosstermInputSource.read()?)
            }
            Self::Terminal(_) => Input::Idle,
            Self::Native(surface) => {
                match tokio::time::timeout(timeout, surface.input.recv()).await {
                    Ok(Some(NativeInput::Event(event))) => {
                        if let Event::Resize(w, _) = event {
                            surface.cols = w.max(1);
                        }
                        Input::Event(event)
                    }
                    Ok(Some(command)) => Input::Native(command),
                    Err(_) => Input::Idle,
                    Ok(None) => Input::Closed,
                }
            }
        })
    }
}
