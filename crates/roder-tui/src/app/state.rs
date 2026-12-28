use super::*;

/// Project identity for the controller. Only the terminal follows process cwd.
#[derive(Default)]
pub(super) enum ProjectRoot {
    #[default]
    Process,
    Local(String),
    Ssh(String),
}

impl ProjectRoot {
    pub(super) fn cwd(&self) -> Option<&str> {
        match self {
            Self::Process => None,
            Self::Local(path) | Self::Ssh(path) => Some(path),
        }
    }

    pub(super) fn ssh_path(&self) -> Option<&str> {
        match self {
            Self::Ssh(path) => Some(path),
            _ => None,
        }
    }

    pub(super) fn local_dir(&self) -> Option<PathBuf> {
        match self {
            Self::Process => std::env::current_dir().ok(),
            Self::Local(path) => Some(PathBuf::from(path)),
            Self::Ssh(_) => None,
        }
    }

    pub(super) fn theme_directories(&self) -> Vec<PathBuf> {
        let local = self.local_dir();
        match self {
            Self::Process => crate::theme::discovery::directories_for(local.as_deref()),
            Self::Local(_) | Self::Ssh(_) => {
                crate::theme::discovery::flash_directories(local.as_deref())
            }
        }
    }
}

pub struct TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) client: C,
    pub(in crate::app) startup_events: Option<C::EventReceiver>,
    pub(in crate::app) thread_id: String,
    pub(in crate::app) project: ProjectRoot,
    pub(in crate::app) thread_checkout: Option<PathBuf>,
    /// Workspace/root the TUI created at startup. Sent with `skills/list` so the
    /// server resolves the full workspace skill registry (not just the global
    /// snapshot, which only holds built-ins until a turn runs).
    pub(in crate::app) workspace_id: Option<String>,
    pub(in crate::app) root_id: Option<String>,
    pub(in crate::app) thread_title: Option<String>,
    pub(in crate::app) backend_ui: backend_ui::BackendUiState,
    pub(in crate::app) thread_message_count: usize,
    pub(in crate::app) active_turn_id: Option<String>,
    pub(in crate::app) last_completed_turn: Option<String>,
    pub(in crate::app) pending_turn_requests: Vec<PendingTurnRequest>,
    pub(in crate::app) prompt_admission: PromptAdmission,
    pub(in crate::app) openers: browser::Openers,
    pub(in crate::app) source_copy: source_copy::SourceCopyUi,
    pub(in crate::app) active_turn_timer: TurnTimer,
    /// Wall-clock time of the most recently received backend event. Drives the
    /// stuck-turn watchdog that recovers from dropped completion events.
    pub(in crate::app) last_event_at: Instant,
    /// Set when the event broadcast channel reported lag (dropped events) while
    /// a turn was active. The watchdog only force-recovers a stuck "working"
    /// state when a lag actually dropped events, to avoid clobbering a genuinely
    /// long-running turn.
    pub(in crate::app) lagged_during_active_turn: bool,
    /// Drives the terminal's native OSC 9;4 progress indicator from turn state.
    pub(in crate::app) progress: ProgressReporter,
    pub(in crate::app) working_status: surface::WorkingStatus,
    pub(in crate::app) current_turn_input_tokens: u32,
    pub(in crate::app) current_turn_output_tokens: u32,
    pub(in crate::app) current_turn_reasoning_tokens: Option<u32>,
    pub(in crate::app) current_turn_total_tokens: u32,
    pub(in crate::app) thread_tokens: u64,
    pub(in crate::app) context_window_tokens: u64,
    pub(in crate::app) context_breakdown: ContextWindowBreakdown,
    pub(in crate::app) provider: String,
    pub(in crate::app) model: String,
    pub(in crate::app) model_context_window: Option<u32>,
    pub(in crate::app) context_settings: context_settings::ContextSettings,
    pub(in crate::app) context_counter_hovered: bool,
    pub(in crate::app) last_frame_size: ratatui::layout::Size,
    pub(in crate::app) selectable_lines: Vec<SelectableLine>,
    pub(in crate::app) transcript_links: transcript_hyperlinks::LinkHits,
    pub(in crate::app) command_key: transcript_hyperlinks::CommandKey,
    pub(in crate::app) mouse: mouse_layer::MouseLayer,
    pub(in crate::app) mouse_selection: Option<MouseSelection>,
    pub(in crate::app) copied_helper: Option<CopiedHelper>,
    pub(in crate::app) reasoning_effort: String,
    pub(in crate::app) composer: TextArea<'static>,
    pub(in crate::app) timeline: TimelineState,
    pub(in crate::app) resume_history: ResumeHistoryState,
    pub(in crate::app) team_ui: TeamUiState,
    pub(in crate::app) agent_activity: agent_activity::AgentActivityState,
    pub(in crate::app) side_chat: side_chat::SideChats,
    pub(in crate::app) team_timelines: HashMap<String, TimelineState>,
    pub(in crate::app) plan_panel: PlanPanelState,
    pub(in crate::app) tool_names: HashMap<String, String>,
    pub(in crate::app) exec_session_tools: HashMap<u64, String>,
    pub(in crate::app) stdin_tool_sessions: HashMap<String, u64>,
    pub(in crate::app) hidden_stdin_tools: HashSet<String>,
    pub(in crate::app) events: Vec<String>,
    pub(in crate::app) animation_frame: u64,
    pub(in crate::app) welcome: welcome::Welcome,
    pub(in crate::app) show_event_log: bool,
    pub(in crate::app) show_palette: bool,
    pub(in crate::app) supports_a2ui: bool,
    pub(in crate::app) native_models: palette_ui::NativeModelPicker,
    pub(in crate::app) mcp: pickers::McpMenu,
    pub(in crate::app) palette_entries: Vec<PaletteEntry>,
    pub(in crate::app) switcher: super::palette_ui::ThreadSwitcher,
    pub(in crate::app) palette_query: String,
    pub(in crate::app) palette_source_filter: Option<String>,
    pub(in crate::app) palette_state: ListState,
    pub(in crate::app) enabled_palette_sources: HashSet<String>,
    pub(in crate::app) show_provider_popup: bool,
    pub(in crate::app) show_shortcuts_dialog: bool,
    pub(in crate::app) provider_popup_screen: ProviderPopupScreen,
    pub(in crate::app) provider_choices: Vec<ProviderChoice>,
    pub(in crate::app) model_options: Vec<ProviderOption>,
    pub(in crate::app) pending_reasoning_model: Option<ProviderOption>,
    pub(in crate::app) pending_api_key: Option<ApiKeyTarget>,
    pub(in crate::app) provider_menu_items: Vec<ProviderMenuItem>,
    pub(in crate::app) provider_menu_filter: String,
    pub(in crate::app) provider_state: ListState,
    pub(in crate::app) working_spinner: WorkingSpinner,
    /// The animation shown in the settings menu, and when it started.
    pub(in crate::app) stream_preview: Option<(StreamAnimation, Instant)>,
    pub(in crate::app) scroll_settings: ScrollSettings,
    pub(in crate::app) timeline_settings: TimelineSettings,
    pub(in crate::app) web_search_mode: HostedWebSearchMode,
    pub(in crate::app) web_search_external_provider: Option<String>,
    pub(in crate::app) web_search_providers: Vec<WebSearchProviderStatus>,
    pub(in crate::app) search_index_enabled: bool,
    pub(in crate::app) command_shell: String,
    pub(in crate::app) command_shell_options: Vec<String>,
    pub(in crate::app) file_backed_dynamic_context: bool,
    pub(in crate::app) confirm_dialog: Option<ConfirmDialogState>,
    pub(in crate::app) user_input_dialog: Option<UserInputDialogState>,
    pub(in crate::app) tool_detail_modal: Option<ToolDetailModal>,
    pub(in crate::app) plugin_browser: Option<PluginBrowserState>,
    pub(in crate::app) chrome_panel: Option<chrome::ChromePanelState>,
    /// Findings of the most recent completed review, awaiting keep/drop.
    pub(in crate::app) review_panel: Option<ReviewPanelState>,
    /// Publisher preselected by `/review --publish <id>`; `None` lets the
    /// server pick when exactly one publisher is installed.
    pub(in crate::app) review_publisher: Option<String>,
    /// Label carried by `review.started`, reused as the transcript heading
    /// when the findings land.
    pub(in crate::app) review_label: Option<String>,
    pub(in crate::app) remote_panel: RemotePanelController,
    pub(in crate::app) roadmap_mode: Option<RoadmapModeState>,
    /// Persistent agent-swarm mode (roadmap 104): when on, normal prompts are
    /// prefixed with a swarm reminder nudging the model to use `agent_swarm`.
    pub(in crate::app) swarm_mode: bool,
    /// Persistent ultra mode: when on, the runtime injects proactive multi-agent
    /// policy for any model (not only Codex Sol/Terra Ultra effort).
    pub(in crate::app) ultra_mode: bool,
    pub(in crate::app) image_attachments: Vec<PromptAttachment>,
    pub(in crate::app) desktop_queue: super::desktop_queue::DesktopQueue,
    pub(in crate::app) queued_prompts: PromptQueue,
    pub(in crate::app) queue_reorder: queue_reorder::QueueReorder,
    pub(in crate::app) drafts: super::drafts::DraftStore,
    pub(in crate::app) agent_backend: AgentBackendChoice,
    /// Model picks stay with the thread instead of becoming the saved default.
    pub(in crate::app) keep_default_model: bool,
    /// Backends this binary can relaunch into; build features decide the set.
    pub(in crate::app) available_agent_backends: Vec<AgentBackendChoice>,
    pub(in crate::app) requested_agent_backend: Option<RequestedBackendSwitch>,
    pub(in crate::app) claude_menu: Option<claude_menu::Menu>,
    pub(in crate::app) last_user_prompt: Option<PendingPrompt>,
    pub(in crate::app) command_catalog: Vec<CommandDescriptor>,
    pub(in crate::app) slash_command_selection: usize,
    pub(in crate::app) file_completion_cache: Vec<FileCompletionItem>,
    pub(in crate::app) skill_completion_cache: Vec<SkillDescriptor>,
    pub(in crate::app) inline_completion_selection: usize,
    pub(in crate::app) mention: mention::MentionState,
    pub(in crate::app) voice: VoiceState,
    /// Shortcuts from `[tui.keymap]`, layered over the defaults.
    pub(in crate::app) keymap: crate::keymap::Keymap,
    /// Config warnings shown once the transcript is visible.
    pub(in crate::app) startup_warnings: Vec<String>,
    pub(in crate::app) workflows: workflows::WorkflowUiState,
    pub(in crate::app) policy_mode: PolicyMode,
    pub(in crate::app) flash: bool,
    pub(in crate::app) current_goal: Option<ThreadGoal>,
    pub(in crate::app) goal_editor: Option<goals::GoalEditor>,
    pub(in crate::app) compaction_active: bool,
    /// Wall-clock start of the active compaction pass (provider or local).
    pub(in crate::app) compaction_started_at: Option<Instant>,
    /// Best-effort token estimate captured when compaction started.
    pub(in crate::app) compaction_tokens_before: Option<u32>,
    pub(in crate::app) theme: Theme,
    /// Id of the currently-applied theme (basename of the `.css` file). `None`
    /// when running on the compiled-in baseline because no theme file was
    /// discoverable at startup. The palette's Themes source consults this to
    /// flag the active row. Read from `palette_ui::open_palette` (currently
    /// orphan code awaiting input-loop wiring).
    #[allow(dead_code)]
    pub(crate) active_theme_id: Option<String>,
    /// While the Themes submenu is open, this holds the `(theme,
    /// active_theme_id)` pair from before the user entered it. Each navigation
    /// in the submenu replaces `self.theme` with a live preview; `Esc` /
    /// `Back` restores from this snapshot, `Enter` commits and clears it.
    pub(in crate::app) theme_preview_baseline: Option<(Theme, Option<String>)>,
}

#[derive(Debug, Clone, Default, Eq, PartialEq)]
pub enum TuiStartup {
    #[default]
    NewThread,
    ResumeMenu,
    ResumeThread(String),
    RoadmapOpen {
        path: Option<String>,
    },
    TeamAttach {
        team_id: String,
        member_id: String,
    },
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct TuiExitSummary {
    pub thread_id: String,
    pub title: String,
    pub model: String,
    pub message_count: usize,
    pub resume_command: String,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(in crate::app) struct ThreadParts {
    pub(in crate::app) thread_id: String,
    pub(in crate::app) provider: String,
    pub(in crate::app) thread_model: String,
    pub(in crate::app) requested_model: String,
    pub(in crate::app) reasoning: String,
    pub(in crate::app) thread_title: Option<String>,
    pub(in crate::app) thread_message_count: usize,
}

#[derive(Debug, Default)]
pub(in crate::app) struct ResumeHistoryState {
    pub(in crate::app) older_items: Vec<thread_resume::ResumeItem>,
    pub(in crate::app) loaded_items: usize,
    pub(in crate::app) loaded_messages: usize,
    pub(in crate::app) total_items: usize,
    pub(in crate::app) before: Option<String>,
    pub(in crate::app) seen: HashMap<String, thread_resume::SeenTurn>,
    pub(in crate::app) consumed_cursors: HashSet<String>,
    pub(in crate::app) revision: u64,
    pub(in crate::app) error: Option<String>,
    pub(in crate::app) pending:
        Option<tokio::task::JoinHandle<anyhow::Result<roder_protocol::ThreadHistoryReadResult>>>,
}

impl Drop for ResumeHistoryState {
    fn drop(&mut self) {
        if let Some(pending) = &self.pending {
            pending.abort();
        }
    }
}

impl ResumeHistoryState {
    pub(in crate::app) fn has_older_items(&self) -> bool {
        !self.older_items.is_empty() || self.before.is_some()
    }
}

#[derive(Debug, serde::Deserialize)]
pub(in crate::app) struct RoadmapThreadResponse {
    pub(in crate::app) thread: ThreadAttachment,
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(super) fn project_cwd(&self) -> Option<&str> {
        self.project.cwd()
    }

    pub fn enter_roadmap_mode(&mut self, path: Option<String>) {
        let label = path.clone().unwrap_or_else(|| "roadmap".to_string());
        let workspace = self.project.local_dir();
        let state = workspace
            .as_deref()
            .and_then(|workspace| RoadmapModeState::load(workspace, path.clone()).ok())
            .unwrap_or_else(|| RoadmapModeState::new(path));
        self.roadmap_mode = Some(state);
        self.push_event(format!("Roadmapping mode: {label}"));
    }

    pub fn exit_summary(&self) -> TuiExitSummary {
        self.thread_exit_summary()
    }
}
