use super::*;

impl<C: AppClient> TuiApp<C> {
    pub(in crate::app) async fn from_thread_parts(
        client: C,
        remote_panel_server: Option<Arc<dyn RemoteHost>>,
        project: ProjectRoot,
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
        let dirs = project.theme_directories();
        let theme = Theme::for_terminal_themed(&dirs);
        let local = project.local_dir();
        let remote_panel = RemotePanelController::new(
            remote_panel_server,
            project
                .cwd()
                .map(str::to_owned)
                .or_else(|| local.as_ref().map(|path| path.display().to_string())),
        );
        // Mirror the resolution that for_terminal_themed performed so the
        // palette's Themes source can flag the active row consistently. If
        // discovery yields nothing we leave this as `None` and the palette
        // will show no row as active.
        let active_theme_id = {
            let entries = crate::theme::discover_themes(&dirs);
            {
                let configured = crate::theme::discovery::configured_active_theme();
                crate::theme::discovery::active_theme(&entries, configured.as_deref())
                    .map(|e| e.id.clone())
            }
        };
        let policy_state = thread_state(&client, &thread_id).await.ok();
        let settings_state = settings_get(&client).await.ok();
        let web_search_warning = settings_state.as_ref().and_then(web_search_warning);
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
        let file_completion_cache = local
            .as_deref()
            .map(workspace_file_completion_items)
            .unwrap_or_default();
        let skill_completion_cache = skills_list_for_composer(&client)
            .await
            .ok()
            .filter(|skills| !skills.is_empty())
            .unwrap_or_else(|| {
                if project.ssh_path().is_some() {
                    Vec::new()
                } else {
                    local_skill_completion_items(local.as_deref())
                }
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
            thread_checkout: None,
            project,
            workspace_id: None,
            root_id: None,
            thread_title,
            backend_ui: backend_ui::BackendUiState::default(),
            thread_message_count,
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
            provider,
            model: selected_model,
            model_context_window,
            context_settings,
            context_counter_hovered: false,
            last_frame_size: Default::default(),
            selectable_lines: Vec::new(),
            transcript_links: transcript_hyperlinks::LinkHits::default(),
            command_key: transcript_hyperlinks::CommandKey::default(),
            mouse: Default::default(),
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
            enabled_palette_sources: tui_config.enabled_palette_source_ids(),
            show_provider_popup: false,
            show_shortcuts_dialog: false,
            provider_popup_screen: ProviderPopupScreen::Main,
            provider_choices: Vec::new(),
            model_options,
            pending_reasoning_model: None,
            pending_api_key: None,
            provider_menu_items: Vec::new(),
            provider_menu_filter: String::new(),
            provider_state,
            stream_preview: None,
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
                        turn_id: ev.turn_id.clone(),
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
            desktop_queue: Default::default(),
            queued_prompts: PromptQueue::default(),
            queue_reorder: Default::default(),
            drafts: Default::default(),
            agent_backend,
            keep_default_model: false,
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
            startup_warnings: tui_config
                .keymap_warnings
                .iter()
                .cloned()
                .chain(web_search_warning)
                .collect(),
            workflows: workflows::WorkflowUiState::default(),
            flash: false,
            policy_mode: policy_state
                .as_ref()
                .map(|state| state.mode)
                .unwrap_or_default(),
            current_goal,
            goal_editor: None,
            side_chat: Default::default(),
            compaction_active: false,
            compaction_started_at: None,
            compaction_tokens_before: None,
            theme,
            active_theme_id,
            theme_preview_baseline: None,
        })
    }
}
