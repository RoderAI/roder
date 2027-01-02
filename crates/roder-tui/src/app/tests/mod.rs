use super::*;
use std::sync::{Arc, Mutex as StdMutex};

use ratatui::{Terminal, backend::TestBackend};
use roder_api::teams::{TeamMemberDescriptor, TeamMemberRole, TeamMemberStatus};
use roder_app_server::AppServer;
use roder_core::Runtime;
use roder_protocol::{
    Item, ProviderDescriptor, ProvidersListResult, SpeechProvidersListResult, Thread,
    ThreadItemStatus, ThreadStatus, Turn,
};

mod approvals_and_dialogs;
mod completions_and_slash;
mod context_and_usage;
pub(in crate::app) mod mouse;
mod picker_and_models;
mod project_paths;
mod prompt_and_resume;
mod rendering_and_widgets;
mod roadmap_and_teams;
mod selection_and_mouse;
mod shortcuts_and_queue;
mod theme_and_config;
mod turn_lifecycle;

pub(in crate::app) fn test_app() -> TuiApp<LocalAppClient> {
    let server = Arc::new(AppServer::new(Arc::new(
        Runtime::fake().expect("fake runtime"),
    )));
    test_app_with_client(LocalAppClient::new(server.clone()), server)
}

pub(in crate::app) fn test_app_with_client<C: AppClient>(
    client: C,
    server: Arc<AppServer>,
) -> TuiApp<C> {
    let theme = Theme::for_dark_background(true);
    TuiApp {
        project: Default::default(),
        thread_checkout: None,
        client,
        startup_events: None,
        thread_id: "thread-test".to_string(),
        workspace_id: None,
        root_id: None,
        thread_title: None,
        backend_ui: backend_ui::BackendUiState::default(),
        thread_message_count: 0,
        active_turn_id: None,
        last_completed_turn: None,
        pending_turn_requests: Vec::new(),
        prompt_admission: PromptAdmission::default(),
        openers: Default::default(),
        source_copy: source_copy::SourceCopyUi::default(),
        active_turn_timer: TurnTimer::default(),
        last_event_at: Instant::now(),
        lagged_during_active_turn: false,
        progress: ProgressReporter::default(),
        working_status: Default::default(),
        current_turn_input_tokens: 0,
        current_turn_output_tokens: 0,
        current_turn_reasoning_tokens: None,
        current_turn_total_tokens: 0,
        thread_tokens: 0,
        context_window_tokens: 0,
        context_breakdown: ContextWindowBreakdown::default(),
        provider: "mock".to_string(),
        model: "mock".to_string(),
        model_context_window: None,
        context_settings: context_settings::ContextSettings::default(),
        context_counter_hovered: false,
        last_frame_size: ratatui::layout::Size::new(100, 0),
        selectable_lines: Vec::new(),
        transcript_links: transcript_hyperlinks::LinkHits::default(),
        command_key: transcript_hyperlinks::CommandKey::default(),
        mouse: Default::default(),
        mouse_selection: None,
        copied_helper: None,
        reasoning_effort: "medium".to_string(),
        composer: composer_textarea(theme),
        timeline: TimelineState::default(),
        resume_history: ResumeHistoryState::default(),
        team_ui: TeamUiState::default(),
        agent_activity: agent_activity::AgentActivityState::default(),
        team_timelines: HashMap::new(),
        plan_panel: PlanPanelState::default(),
        tool_names: HashMap::new(),
        exec_session_tools: HashMap::new(),
        stdin_tool_sessions: HashMap::new(),
        hidden_stdin_tools: HashSet::new(),
        events: Vec::new(),
        animation_frame: 0,
        welcome: welcome::Welcome::default(),
        show_event_log: false,
        show_palette: false,
        supports_a2ui: false,
        native_models: Default::default(),
        mcp: Default::default(),
        palette_entries: Vec::new(),
        switcher: Default::default(),
        palette_query: String::new(),
        palette_source_filter: None,
        palette_state: ListState::default(),
        enabled_palette_sources: HashSet::new(),
        show_provider_popup: false,
        show_shortcuts_dialog: false,
        provider_popup_screen: ProviderPopupScreen::Main,
        provider_choices: Vec::new(),
        model_options: Vec::new(),
        pending_reasoning_model: None,
        pending_api_key: None,
        provider_menu_items: Vec::new(),
        provider_menu_filter: String::new(),
        provider_state: ListState::default(),
        stream_preview: None,
        working_spinner: WorkingSpinner::Dots,
        scroll_settings: ScrollSettings::default(),
        timeline_settings: TimelineSettings::default(),
        web_search_mode: HostedWebSearchMode::Cached,
        web_search_external_provider: None,
        web_search_providers: Vec::new(),
        search_index_enabled: true,
        command_shell: "bash".to_string(),
        command_shell_options: vec!["zsh".to_string(), "bash".to_string()],
        file_backed_dynamic_context: true,
        confirm_dialog: None,
        user_input_dialog: None,
        tool_detail_modal: None,
        plugin_browser: None,
        chrome_panel: None,
        review_panel: None,
        review_publisher: None,
        review_label: None,
        remote_panel: RemotePanelController::with_listen(
            Some(server),
            "ws://127.0.0.1:0".to_string(),
            Some("/tmp/roder".to_string()),
        ),
        roadmap_mode: None,
        swarm_mode: false,
        ultra_mode: false,
        image_attachments: Vec::new(),
        desktop_queue: Default::default(),
        queued_prompts: PromptQueue::default(),
        queue_reorder: Default::default(),
        drafts: Default::default(),
        agent_backend: AgentBackendChoice::default(),
        keep_default_model: false,
        available_agent_backends: AgentBackendChoice::ALL.to_vec(),
        requested_agent_backend: None,
        claude_menu: None,
        last_user_prompt: None,
        command_catalog: built_in_command_catalog(),
        slash_command_selection: 0,
        file_completion_cache: Vec::new(),
        skill_completion_cache: Vec::new(),
        inline_completion_selection: 0,
        mention: mention::MentionState::default(),
        voice: VoiceState::default(),
        keymap: crate::keymap::Keymap::default(),
        startup_warnings: Vec::new(),
        workflows: workflows::WorkflowUiState::default(),
        policy_mode: PolicyMode::Default,
        flash: false,
        current_goal: None,
        goal_editor: None,
        side_chat: Default::default(),
        compaction_active: false,
        compaction_started_at: None,
        compaction_tokens_before: None,
        theme,
        active_theme_id: None,
        theme_preview_baseline: None,
    }
}

pub(in crate::app) fn test_provider_option(
    provider_id: &str,
    provider_name: &str,
    model_id: &str,
) -> ProviderOption {
    ProviderOption {
        provider_id: provider_id.to_string(),
        provider_name: provider_name.to_string(),
        provider_auth_type: ProviderAuthType::ApiKey,
        provider_authenticated: true,
        model_id: model_id.to_string(),
        model_name: String::new(),
        routing_option_id: None,
        label: format!("roder/{provider_id}/{model_id}"),
        context_window: None,
        default_reasoning: None,
        reasoning_options: Vec::new(),
    }
}

pub(in crate::app) fn test_thread_with_items(id: &str, items: Vec<Item>) -> Thread {
    Thread {
        id: id.to_string(),
        preview: String::new(),
        tool_allowlist: Vec::new(),
        service_tier: None,
        developer_instructions: None,
        external_tools: Vec::new(),
        runner: None,
        parent_thread_id: None,
        workspace_fork: None,
        model_provider: "mock".to_string(),
        model: "mock".to_string(),
        selection_mode: None,
        created_at: 0,
        updated_at: 0,
        status: ThreadStatus {
            kind: "idle".to_string(),
            active_turn_id: None,
            active_flags: Vec::new(),
        },
        cwd: "/tmp".to_string(),
        workspace_id: None,
        root_id: None,
        name: None,
        message_count: None,
        usage: None,
        turns: Some(vec![Turn {
            id: format!("turn-{id}"),
            items,
            items_view: "all".to_string(),
            status: "completed".to_string(),
            error: None,
            started_at: None,
            completed_at: None,
            duration_ms: None,
            usage: None,
            finish_reason: None,
        }]),
    }
}

pub(in crate::app) fn test_user_item(id: usize) -> Item {
    Item::UserMessage {
        id: format!("user-{id}"),
        text: format!("prompt {id}"),
        images: Vec::new(),
        status: None,
    }
}

pub(in crate::app) fn test_agent_item(id: usize) -> Item {
    Item::AgentMessage {
        id: format!("agent-{id}"),
        text: format!("reply {id}"),
        phase: None,
        status: None,
    }
}

#[derive(Clone)]
pub(in crate::app) struct RecordingClient {
    pub(in crate::app) requests: Arc<StdMutex<Vec<JsonRpcRequest>>>,
    pub(in crate::app) response_error: Option<roder_protocol::JsonRpcError>,
    pub(in crate::app) branch_result: Option<roder_protocol::ThreadBranchResult>,
    pub(in crate::app) pi_resume_thread: Option<Thread>,
    pub(in crate::app) events: tokio::sync::broadcast::Sender<roder_api::events::EventEnvelope>,
    pub(in crate::app) notifications:
        tokio::sync::broadcast::Sender<roder_protocol::JsonRpcNotification>,
}

impl RecordingClient {
    pub(in crate::app) fn new() -> Self {
        let (events, _) = tokio::sync::broadcast::channel(16);
        let (notifications, _) = tokio::sync::broadcast::channel(16);
        Self {
            requests: Arc::new(StdMutex::new(Vec::new())),
            response_error: None,
            branch_result: None,
            pi_resume_thread: None,
            events,
            notifications,
        }
    }

    pub(in crate::app) async fn next_request(&self) -> JsonRpcRequest {
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                if let Some(request) = self.requests.lock().unwrap().first().cloned() {
                    break request;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("recorded request")
    }
}

#[async_trait::async_trait]
impl AppClient for RecordingClient {
    type EventReceiver = tokio::sync::broadcast::Receiver<roder_api::events::EventEnvelope>;
    type NotificationReceiver =
        tokio::sync::broadcast::Receiver<roder_protocol::JsonRpcNotification>;

    async fn send_request(&self, request: JsonRpcRequest) -> JsonRpcResponse {
        let id = request.id.clone();
        let result = match request.method.as_str() {
            "thread/set_mode" => {
                Some(serde_json::json!({"mode": request.params.as_ref().unwrap()["mode"]}))
            }
            "workflows/scripts/list" => Some(serde_json::json!({"scripts": [], "skipped": []})),
            "speech/transcribe" => Some(serde_json::json!({
                "provider": "mock",
                "model": "mock-stt",
                "text": "dictated text",
                "segments": [],
            })),
            "thread/resume" if let Some(thread) = &self.pi_resume_thread => {
                use roder_api::backend::{BackendUiAction, BackendUiUpdate};
                let event = RoderEvent::BackendUiUpdated(BackendUiUpdate {
                    thread_id: thread.id.clone(),
                    turn_id: None,
                    action: BackendUiAction::ComposerText {
                        text: "startup suggestion".into(),
                    },
                });
                self.events
                    .send(roder_api::events::EventEnvelope {
                        event_id: "startup-ui".into(),
                        seq: 1,
                        timestamp: time::OffsetDateTime::UNIX_EPOCH,
                        source: event.source(),
                        kind: event.kind().into(),
                        thread_id: Some(thread.id.clone()),
                        turn_id: None,
                        event,
                    })
                    .expect("subscribe before resuming Pi");
                Some(serde_json::json!({"thread":thread,"hasMore":false}))
            }
            "thread/branch_points" if self.branch_result.is_some() => {
                Some(serde_json::json!({"points":[{"turnId":"saved-1","text":"original prompt"}]}))
            }
            "thread/side/start" => {
                Some(serde_json::json!({ "thread": test_thread_with_items("side-1", vec![]) }))
            }
            "thread/side/end" => Some(serde_json::json!({ "threadId": "side-1" })),
            "thread/branch" => self
                .branch_result
                .as_ref()
                .map(|result| serde_json::to_value(result).expect("branch result serializes")),
            "thread/rename" => Some(serde_json::json!({
                "threadId": request.params.as_ref().unwrap()["threadId"],
                "name": request.params.as_ref().unwrap()["name"],
            })),
            "commands/list" if self.branch_result.is_some() => {
                Some(serde_json::json!({"commands":[]}))
            }
            _ => Some(serde_json::json!({ "turnId": "turn-recorded" })),
        };
        self.requests.lock().unwrap().push(request);
        JsonRpcResponse {
            jsonrpc: "2.0".to_string(),
            id,
            result: result.filter(|_| self.response_error.is_none()),
            error: self.response_error.clone(),
        }
    }

    fn subscribe_events(&self) -> Self::EventReceiver {
        self.events.subscribe()
    }

    fn subscribe_notifications(&self) -> Self::NotificationReceiver {
        self.notifications.subscribe()
    }
}

pub(in crate::app) fn rendered_timeline_text<C: AppClient>(app: &mut TuiApp<C>) -> String {
    let render = app.timeline.render(app.theme, Rect::new(0, 0, 100, 200));
    rendered_text_rows(&render.text, 100, 200, render.text_scroll)
        .into_iter()
        .map(|row| row.text)
        .collect::<Vec<_>>()
        .join("\n")
}

pub(in crate::app) fn temp_roadmap_workspace() -> PathBuf {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("roder-tui-roadmap-{unique}"));
    std::fs::create_dir_all(path.join("roadmap")).unwrap();
    path
}

pub(in crate::app) async fn start_test_thread(app: &TuiApp<LocalAppClient>) -> ThreadStartResult {
    let cwd = std::env::current_dir().unwrap().display().to_string();
    let (workspace_id, root_id) = create_single_root_workspace(&app.client, &cwd)
        .await
        .unwrap();
    let res = app
        .client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("thread/start")),
            method: "thread/start".to_string(),
            params: Some(
                serde_json::to_value(ThreadStartParams {
                    selection: None,
                    workspace_id,
                    root_id: Some(root_id),
                    model: Some("mock".to_string()),
                    model_provider: Some("mock".to_string()),
                    reasoning: None,
                    cwd: None,
                    tool_allowlist: None,
                    service_tier: None,
                    developer_instructions: None,
                    external_tools: None,
                    mcp_auth_token: None,
                    runner: None,
                    ephemeral: false,
                })
                .unwrap(),
            ),
        })
        .await;
    decode_response::<ThreadStartResult>(res).unwrap()
}

pub(in crate::app) fn test_members() -> Vec<TeamMemberDescriptor> {
    vec![
        test_member("lead", TeamMemberRole::Lead, "Lead", "thread-lead"),
        test_member(
            "member-1",
            TeamMemberRole::Teammate,
            "Builder",
            "thread-builder",
        ),
    ]
}

pub(in crate::app) fn test_member(
    id: &str,
    role: TeamMemberRole,
    name: &str,
    thread_id: &str,
) -> TeamMemberDescriptor {
    TeamMemberDescriptor {
        id: id.to_string(),
        role,
        name: name.to_string(),
        task_name: None,
        agent_path: None,
        thread_id: thread_id.to_string(),
        parent_thread_id: None,
        current_turn_id: None,
        model_provider: None,
        model: None,
        policy_mode: PolicyMode::Default,
        status: TeamMemberStatus::Idle,
        final_message: None,
        terminal_error: None,
        pane_id: None,
    }
}

pub(in crate::app) fn sample_user_input_questions() -> Value {
    serde_json::json!([
        {
            "header": "Failing e2e test before release",
            "id": "release",
            "question": "How do you want to handle it?",
            "options": [
                { "label": "fix-first", "description": "Fix the test before releasing." },
                { "label": "ship-anyway", "description": "Release and follow up." }
            ]
        },
        {
            "header": "Scope",
            "id": "scope",
            "question": "Which path?",
            "options": [
                { "label": "claude-code", "description": "Only the claude path." },
                { "label": "all", "description": "Every provider." }
            ]
        }
    ])
}

pub(in crate::app) fn spans_text(spans: &[Span<'_>]) -> String {
    spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect::<String>()
}

pub(in crate::app) fn skill_descriptor(name: &str) -> SkillDescriptor {
    SkillDescriptor {
        id: format!("workspace:{name}"),
        name: name.to_string(),
        canonical_path: format!("workspace://.agents/skills/{name}/SKILL.md"),
        source: roder_api::skills::SkillSource::Workspace,
        exposure: roder_api::skills::SkillExposure::DirectOnly,
        activation: SkillActivationState::Enabled,
        description: format!("{name} helper"),
        short_description: None,
        experimental: false,
        diagnostics: Vec::new(),
        agent_metadata: None,
    }
}
