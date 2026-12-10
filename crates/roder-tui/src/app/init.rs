use super::*;

impl TuiApp<LocalAppClient> {
    pub async fn new(client: LocalAppClient, model: String) -> anyhow::Result<Self> {
        Self::new_with_startup(client, model, TuiStartup::NewThread).await
    }

    pub async fn new_with_startup(
        client: LocalAppClient,
        model: String,
        startup: TuiStartup,
    ) -> anyhow::Result<Self> {
        let remote_panel_server = client.app_server();
        TuiApp::new_with_startup_and_remote(client, model, startup, remote_panel_server).await
    }
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub async fn new_with_startup_and_remote(
        client: C,
        model: String,
        startup: TuiStartup,
        remote_panel_server: impl Into<Option<Arc<AppServer>>>,
    ) -> anyhow::Result<Self> {
        // Pi emits extension UI updates during thread/start and thread/resume.
        // Keep the subscription alive until the event loop starts.
        let startup_events = client.subscribe_events();
        if let TuiStartup::TeamAttach { team_id, member_id } = startup.clone() {
            let team = team_read(&client, &team_id)
                .await?
                .team
                .ok_or_else(|| anyhow::anyhow!("team not found: {}", short_id(&team_id)))?;
            let member = team
                .members
                .iter()
                .find(|member| member.id == member_id)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("team member not found: {member_id}"))?;
            let thread_read = thread_resume::read_thread(&client, &member.thread_id).await?;
            let thread = thread_read.thread;
            let lifecycle = thread_read.lifecycle;
            let before = thread_read.before;
            let thread_model = member
                .model
                .clone()
                .filter(|value| !value.trim().is_empty())
                .or_else(|| {
                    thread
                        .as_ref()
                        .map(|thread| thread.model.clone())
                        .filter(|value| !value.trim().is_empty())
                })
                .unwrap_or_else(|| model.clone());
            let provider = member
                .model_provider
                .clone()
                .or_else(|| thread.as_ref().map(|thread| thread.model_provider.clone()))
                .unwrap_or_default();
            let title = Some(format!("{} ({})", member.name, short_id(&team.id)));
            let message_count = thread
                .as_ref()
                .and_then(|thread| thread.turns.as_ref())
                .map(|turns| {
                    turns
                        .iter()
                        .flat_map(|turn| turn.items.iter())
                        .filter(|item| {
                            matches!(item, Item::UserMessage { .. } | Item::AgentMessage { .. })
                        })
                        .count()
                })
                .unwrap_or_default();
            let mut app = Self::from_thread_parts(
                client,
                remote_panel_server,
                ThreadParts {
                    thread_id: member.thread_id.clone(),
                    provider,
                    thread_model,
                    requested_model: String::new(),
                    reasoning: "medium".to_string(),
                    thread_title: title,
                    thread_message_count: message_count,
                },
            )
            .await?;
            app.startup_events = Some(startup_events);
            app.team_ui.set_team(team.id, team.members);
            app.team_ui.focus_member(&member_id);
            app.load_focused_team_timeline();
            if let Some(thread) = thread {
                app.apply_resumed_thread(thread, lifecycle, before);
            }
            return Ok(app);
        }

        if let TuiStartup::ResumeThread(thread_id) = startup.clone() {
            let thread_read = thread_resume::read_thread(&client, &thread_id).await?;
            let thread = thread_read
                .thread
                .ok_or_else(|| anyhow::anyhow!("thread not found: {}", short_id(&thread_id)))?;
            // Pi publishes extension controls during resume. Other providers
            // already supplied the historical transcript, so listen for new
            // deltas immediately, before fetching settings and commands.
            let startup_events = if thread.model_provider == "pi" {
                startup_events
            } else {
                client.subscribe_events()
            };
            let provider = thread.model_provider.clone();
            let thread_model = if thread.model.trim().is_empty() {
                model.clone()
            } else {
                thread.model.clone()
            };
            let title = thread
                .name
                .clone()
                .filter(|title| !title.trim().is_empty())
                .or_else(|| (!thread.preview.trim().is_empty()).then(|| thread.preview.clone()));
            let message_count = thread
                .turns
                .as_ref()
                .map(|turns| {
                    turns
                        .iter()
                        .flat_map(|turn| turn.items.iter())
                        .filter(|item| {
                            matches!(item, Item::UserMessage { .. } | Item::AgentMessage { .. })
                        })
                        .count()
                })
                .unwrap_or_default();
            let mut app = Self::from_thread_parts(
                client,
                remote_panel_server,
                ThreadParts {
                    thread_id: thread_id.clone(),
                    provider,
                    thread_model,
                    requested_model: String::new(),
                    reasoning: "medium".to_string(),
                    thread_title: title,
                    thread_message_count: message_count,
                },
            )
            .await?;
            app.startup_events = Some(startup_events);
            app.apply_resumed_thread(thread, thread_read.lifecycle, thread_read.before);
            return Ok(app);
        }

        let cwd = std::env::current_dir()?.display().to_string();
        let (workspace_id, root_id) = create_single_root_workspace(&client, &cwd).await?;
        let skills_workspace_id = workspace_id.clone();
        let skills_root_id = root_id.clone();
        let (initial_provider, initial_model) = match ModelRef::parse(&model) {
            Ok(model_ref) if roder_api::is_built_in_backend(&model_ref.backend) => {
                (Some(model_ref.provider), model_ref.model_id)
            }
            _ => (None, model.clone()),
        };
        let req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "thread/start".to_string(),
            params: Some(
                serde_json::to_value(ThreadStartParams {
                    selection: None,
                    workspace_id,
                    root_id: Some(root_id),
                    model: (!initial_model.trim().is_empty()).then(|| initial_model.clone()),
                    model_provider: initial_provider,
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
        };

        let res = client.send_request(req).await;
        let started = if let Some(result) = res.result {
            serde_json::from_value::<ThreadStartResult>(result)?
        } else {
            anyhow::bail!("failed to create thread: {:?}", res.error);
        };

        let selected_model = if !started.thread.model.trim().is_empty() {
            started.thread.model.clone()
        } else if !started.model.trim().is_empty() {
            started.model.clone()
        } else {
            initial_model.clone()
        };
        let image_origin = media::ImageOrigin::from_thread(&started.thread);
        let mut app = Self::from_thread_parts(
            client,
            remote_panel_server,
            ThreadParts {
                thread_id: started.thread.id,
                provider: started.model_provider,
                thread_model: selected_model,
                requested_model: initial_model,
                reasoning: started.reasoning,
                thread_title: None,
                thread_message_count: 0,
            },
        )
        .await?;
        app.startup_events = Some(startup_events);
        app.timeline.set_image_origin(image_origin);
        app.workspace_id = Some(skills_workspace_id);
        app.root_id = Some(skills_root_id);

        match startup {
            TuiStartup::NewThread => {}
            TuiStartup::ResumeMenu => {
                app.open_resume_submenu().await;
            }
            TuiStartup::ResumeThread(thread_id) => {
                app.load_thread(thread_id).await;
            }
            TuiStartup::RoadmapOpen { path } => {
                app.enter_roadmap_mode(path);
            }
            TuiStartup::TeamAttach { .. } => {}
        }

        Ok(app)
    }

    pub(in crate::app) async fn from_thread_parts(
        client: C,
        remote_panel_server: impl Into<Option<Arc<AppServer>>>,
        parts: ThreadParts,
    ) -> anyhow::Result<Self> {
        let ThreadParts {
            thread_id,
            provider,
            thread_model,
            requested_model,
            reasoning,
            thread_title,
            thread_message_count,
        } = parts;
        let mut provider_state = ListState::default();
        provider_state.select(Some(0));
        let theme = Theme::for_terminal_themed();
        let remote_panel = RemotePanelController::new(
            remote_panel_server,
            std::env::current_dir()
                .ok()
                .map(|path| path.display().to_string()),
        );
        // Mirror the resolution that for_terminal_themed performed so the
        // palette's Themes source can flag the active row consistently. If
        // discovery yields nothing we leave this as `None` and the palette
        // will show no row as active.
        let active_theme_id = {
            let dirs = crate::theme::discovery::default_directories();
            let entries = crate::theme::discover_themes(&dirs);
            {
                let configured = crate::theme::discovery::configured_active_theme();
                crate::theme::discovery::active_theme(&entries, configured.as_deref())
                    .map(|e| e.id.clone())
            }
        };
        let policy_state = thread_state(&client, &thread_id).await.ok();
        let settings_state = settings_get(&client).await.ok();
        let shell_settings = settings_state
            .as_ref()
            .map(|settings| settings.shell.clone())
            .unwrap_or_else(default_shell_settings);
        let tui_config = load_tui_config().unwrap_or_default();
        let agent_backend = settings_state
            .as_ref()
            .and_then(|settings| AgentBackendChoice::from_id(&settings.default_backend))
            .unwrap_or_default();
        let is_pi = agent_backend == AgentBackendChoice::Pi || provider == "pi";
        let selected_model = if requested_model.is_empty() || is_pi {
            thread_model
        } else {
            requested_model
        };
        let context_settings = context_settings::ContextSettings::new(
            settings_state
                .as_ref()
                .and_then(|settings| settings.model_context_window),
        );
        let model_options = if is_pi {
            request_provider_list(&client)
                .await
                .map(|list| provider_options_from_list(&list))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let model_context_window = context_settings.effective_window(
            &provider,
            &selected_model,
            context_window_from_options(&model_options, &provider, &selected_model)
                .or_else(|| context_window_for_provider_model(&provider, &selected_model)),
        );

        let command_catalog = thread_resume::commands_list(&client, &thread_id)
            .await
            .map(commands::with_local_commands)
            .unwrap_or_else(|_| built_in_command_catalog());
        let file_completion_cache = std::env::current_dir()
            .ok()
            .map(|root| workspace_file_completion_items(&root))
            .unwrap_or_default();
        let skill_completion_cache = skills_list_for_composer(&client)
            .await
            .ok()
            .filter(|skills| !skills.is_empty())
            .unwrap_or_else(|| {
                local_skill_completion_items(std::env::current_dir().ok().as_deref())
            });
        let current_goal = goals::thread_goal_get(&client, &thread_id)
            .await
            .ok()
            .and_then(|result| result.goal);
        let scroll_settings = tui_config.scroll_settings();
        let timeline_settings = tui_config.timeline_settings();

        Ok(Self {
            client,
            startup_events: None,
            thread_id,
            workspace_id: None,
            root_id: None,
            thread_title,
            backend_ui: backend_ui::BackendUiState::default(),
            thread_message_count,
            active_turn_id: None,
            pending_turn_requests: Vec::new(),
            prompt_admission: PromptAdmission::default(),
            source_copy: source_copy::SourceCopyUi::default(),
            active_turn_timer: TurnTimer::default(),
            last_event_at: Instant::now(),
            lagged_during_active_turn: false,
            progress: ProgressReporter::default(),
            working_status_override: None,
            current_turn_input_tokens: 0,
            current_turn_output_tokens: 0,
            current_turn_reasoning_tokens: None,
            current_turn_total_tokens: 0,
            thread_tokens: 0,
            context_window_tokens: 0,
            context_breakdown: ContextWindowBreakdown::default(),
            provider,
            model: selected_model,
            model_context_window,
            context_settings,
            context_counter_hovered: false,
            last_frame_width: 0,
            selectable_lines: Vec::new(),
            transcript_links: transcript_hyperlinks::LinkHits::default(),
            command_key: transcript_hyperlinks::CommandKey::default(),
            mouse_selection: None,
            copied_helper: None,
            reasoning_effort: reasoning,
            composer: composer_textarea(theme),
            timeline: TimelineState::new(scroll_settings, timeline_settings),
            resume_history: ResumeHistoryState::default(),
            team_ui: TeamUiState::default(),
            agent_activity: agent_activity::AgentActivityState::default(),
            team_timelines: HashMap::new(),
            plan_panel: PlanPanelState::default(),
            tool_names: HashMap::new(),
            exec_session_tools: HashMap::new(),
            stdin_tool_sessions: HashMap::new(),
            hidden_stdin_tools: HashSet::new(),
            last_plan_counter_area: None,
            events: Vec::new(),
            animation_frame: 0,
            welcome: welcome::Welcome::default(),
            show_event_log: false,
            show_palette: false,
            palette_entries: Vec::new(),
            palette_query: String::new(),
            palette_source_filter: None,
            palette_state: ListState::default(),
            enabled_palette_sources: tui_config.enabled_palette_source_ids(),
            show_provider_popup: false,
            show_shortcuts_dialog: false,
            provider_popup_screen: ProviderPopupScreen::Main,
            provider_choices: Vec::new(),
            model_options,
            pending_reasoning_model: None,
            pending_api_key_provider: None,
            provider_menu_items: Vec::new(),
            provider_menu_filter: String::new(),
            provider_state,
            working_spinner: WorkingSpinner::from_config(tui_config.spinner.as_deref()),
            scroll_settings,
            timeline_settings,
            web_search_mode: settings_state
                .as_ref()
                .map(|settings| settings.web_search.mode)
                .unwrap_or(HostedWebSearchMode::Cached),
            web_search_external_provider: settings_state
                .as_ref()
                .and_then(|settings| settings.web_search.external_provider.clone()),
            web_search_providers: settings_state
                .as_ref()
                .map(|settings| settings.web_search.providers.clone())
                .unwrap_or_default(),
            search_index_enabled: settings_state
                .as_ref()
                .map(|settings| settings.search_index.enabled)
                .unwrap_or(true),
            command_shell: shell_settings.shell,
            command_shell_options: shell_settings.options,
            file_backed_dynamic_context: settings_state
                .map(|settings| settings.file_backed_dynamic_context)
                .unwrap_or(true),
            confirm_dialog: policy_state
                .as_ref()
                .and_then(|s| s.pending_approvals.first())
                .map(|ev| {
                    ConfirmDialogState::new(ConfirmDialog::ToolApproval {
                        approval_id: ev.approval_id.clone(),
                        tool_name: ev.tool_name.clone(),
                        reason: ev.reason.clone(),
                    })
                }),
            user_input_dialog: policy_state
                .as_ref()
                .and_then(|s| s.pending_user_inputs.first())
                .and_then(|ev| {
                    UserInputDialogState::from_event(
                        ev.request_id.clone(),
                        ev.turn_id.clone(),
                        &ev.questions,
                    )
                }),
            tool_detail_modal: None,
            plugin_browser: None,
            chrome_panel: None,
            review_panel: None,
            review_publisher: None,
            review_label: None,
            remote_panel,
            roadmap_mode: None,
            swarm_mode: false,
            ultra_mode: false,
            image_attachments: Vec::new(),
            last_image_attachment_remove_buttons: Vec::new(),
            last_queued_prompt_buttons: Vec::new(),
            hovered_queued_prompt_button: None,
            desktop_queue: Default::default(),
            queued_prompts: PromptQueue::default(),
            agent_backend,
            available_agent_backends: AgentBackendChoice::ALL.to_vec(),
            requested_agent_backend: None,
            claude_menu: None,
            last_user_prompt: None,
            command_catalog,
            slash_command_selection: 0,
            file_completion_cache,
            skill_completion_cache,
            inline_completion_selection: 0,
            mention: mention::MentionState::default(),
            voice: VoiceState::from_config(tui_config.voice.clone().unwrap_or_default()),
            keymap: tui_config.keymap.clone(),
            startup_warnings: tui_config.keymap_warnings.clone(),
            workflows: workflows::WorkflowUiState::default(),
            policy_mode: policy_state
                .as_ref()
                .map(|state| state.mode)
                .unwrap_or_default(),
            pending_plan_exit: policy_state.and_then(|state| state.pending_plan_exit),
            current_goal,
            compaction_active: false,
            compaction_started_at: None,
            compaction_tokens_before: None,
            theme,
            active_theme_id,
            theme_preview_baseline: None,
        })
    }
}

impl<C: AppClient> TuiApp<C> {
    pub async fn attach_desktop_pairing(
        &mut self,
        client: roder_app_server::RemoteAppClient,
    ) -> anyhow::Result<()> {
        self.remote_panel.attach(client).await
    }
}
