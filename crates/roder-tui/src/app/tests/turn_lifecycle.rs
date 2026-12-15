use super::*;

#[test]
fn watchdog_recovers_stuck_turn_after_lag_and_quiet_gap() {
    let mut app = test_app();
    let now = Instant::now();
    app.active_turn_id = Some("turn-1".to_string());
    app.lagged_during_active_turn = true;
    app.last_event_at = now - (STUCK_TURN_RECOVERY_TIMEOUT + Duration::from_secs(1));
    app.recover_stuck_turn_if_needed(now);
    assert!(app.active_turn_id.is_none(), "stuck turn should be cleared");
    assert!(!app.lagged_during_active_turn);
}

#[test]
fn watchdog_keeps_turn_without_observed_lag() {
    let mut app = test_app();
    let now = Instant::now();
    app.active_turn_id = Some("turn-1".to_string());
    app.lagged_during_active_turn = false;
    app.last_event_at = now - (STUCK_TURN_RECOVERY_TIMEOUT + Duration::from_secs(1));
    app.recover_stuck_turn_if_needed(now);
    assert_eq!(
        app.active_turn_id.as_deref(),
        Some("turn-1"),
        "a quiet turn with no observed lag must not be cleared"
    );
}

#[test]
fn watchdog_keeps_turn_with_recent_events() {
    let mut app = test_app();
    let now = Instant::now();
    app.active_turn_id = Some("turn-1".to_string());
    app.lagged_during_active_turn = true;
    app.last_event_at = now;
    app.recover_stuck_turn_if_needed(now);
    assert_eq!(
        app.active_turn_id.as_deref(),
        Some("turn-1"),
        "a turn that is still emitting events must not be cleared"
    );
}

#[test]
fn model_ref_label_formats_canonical_three_part_identifiers() {
    assert_eq!(
        model_ref_label("roder", "roder-cloud", "roder.cloud/free"),
        "roder/roder-cloud/roder.cloud/free"
    );
    assert_eq!(
        model_ref_label("roder", "openrouter", "x-ai/grok-4.6"),
        "roder/openrouter/x-ai/grok-4.6"
    );
    assert_eq!(
        model_ref_label("codex", "openai", "gpt-6.2-astra"),
        "codex/openai/gpt-6.2-astra"
    );
    assert_eq!(
        model_ref_label("pi", "anthropic", "claude-sonnet-4-5"),
        "pi/anthropic/claude-sonnet-4-5"
    );
    assert_eq!(
        model_ref_label("claude-code", "anthropic", "sonnet"),
        "claude-code/anthropic/sonnet"
    );
    assert_eq!(model_ref_label("roder", "mock", "mock"), "roder/mock/mock");
}

#[test]
fn resumed_thread_renders_durable_recovery_warning() {
    let mut app = test_app();
    app.apply_thread_with_lifecycle(
        test_thread_with_items("thread-recovery", Vec::new()),
        roder_api::lifecycle::TurnLifecycleSnapshot {
            records: vec![roder_api::lifecycle::TurnLifecycleRecord::new(
                "thread-recovery".to_string(),
                "turn-recovery".to_string(),
                roder_api::lifecycle::TurnLifecycleState::RecoveryNeeded,
                roder_api::lifecycle::TurnCleanupState::Unknown,
                None,
                time::OffsetDateTime::UNIX_EPOCH,
            )],
            corrupt_record_count: 1,
        },
    );

    let rendered = rendered_timeline_text(&mut app);

    assert!(rendered.contains("Recovery warning: 1 turn was reconciled"));
    assert!(rendered.contains("1 corrupt lifecycle record was skipped"));
    assert!(rendered.contains("roder thread lifecycle"));
    assert!(rendered.contains("thread-recovery --json"));
}

#[tokio::test]
async fn pi_backend_ui_receives_resume_events_before_the_event_loop() {
    let mut client = RecordingClient::new();
    let mut thread = test_thread_with_items("pi-saved", Vec::new());
    thread.model_provider = "pi".into();
    client.pi_resume_thread = Some(thread);
    let server = Arc::new(AppServer::new(Arc::new(
        Runtime::fake().expect("fake runtime"),
    )));
    let mut app = TuiApp::new_with_startup_and_remote(
        client,
        String::new(),
        TuiStartup::ResumeThread("pi-saved".into()),
        Some(server),
    )
    .await
    .unwrap()
    .with_agent_backend(AgentBackendChoice::Pi);
    let envelope = app.startup_events.as_mut().unwrap().try_recv().unwrap();
    let RoderEvent::BackendUiUpdated(update) = envelope.event else {
        panic!("expected the Pi extension's startup update");
    };
    app.apply_backend_ui(update);
    assert_eq!(composer_text(&app.composer), "startup suggestion");
}

#[test]
fn pi_resume_uses_the_resumed_models_context_limit() {
    let mut app = test_app().with_agent_backend(AgentBackendChoice::Pi);
    for (model, limit) in [("custom/a", 32768), ("custom/b", 196608)] {
        app.model_options.push(ProviderOption {
            provider_id: "pi".into(),
            provider_name: "Pi".into(),
            provider_auth_type: ProviderAuthType::None,
            provider_authenticated: true,
            model_id: model.into(),
            model_name: String::new(),
            routing_option_id: None,
            label: model.into(),
            context_window: Some(limit),
            default_reasoning: None,
            reasoning_options: Vec::new(),
        });
        let mut thread = test_thread_with_items(model, Vec::new());
        thread.model_provider = "pi".into();
        thread.model = model.into();
        app.apply_thread(thread);
        assert_eq!(app.model_context_window, Some(limit));
    }
}

#[tokio::test]
async fn pi_branch_switches_threads_and_prefills_without_sending() {
    let mut client = RecordingClient::new();
    let mut child = test_thread_with_items("pi-child", Vec::new());
    child.model_provider = "pi".into();
    client.branch_result = Some(roder_protocol::ThreadBranchResult {
        thread: child,
        prompt: Some("original\nprompt".into()),
        images: vec![InputImage {
            image_url: "data:image/png;base64,YWJj".into(),
        }],
    });
    let server = Arc::new(AppServer::new(Arc::new(
        Runtime::fake().expect("fake runtime"),
    )));
    let mut app =
        test_app_with_client(client.clone(), server).with_agent_backend(AgentBackendChoice::Pi);
    assert!(
        app.command_catalog
            .iter()
            .any(|command| command.name == "branch")
    );
    let source = app.thread_id.clone();
    app.run_slash_command_invocation("branch".into(), String::new())
        .await;
    assert!(app.show_palette);
    assert_eq!(app.palette_entries.len(), 2);
    app.palette_query = "original prompt".into();
    app.handle_palette_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), None)
        .await;
    assert_eq!(app.thread_id, "pi-child");
    assert_eq!(composer_text(&app.composer), "original\nprompt");
    assert_eq!(app.image_attachments.len(), 1);
    let draft = app.take_prepared_prompt().expect("editable branch draft");
    assert_eq!(draft.images[0].image_url, "data:image/png;base64,YWJj");
    assert!(draft.preview_paths.is_empty());
    let requests = client.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0].method, "thread/branch_points");
    assert_eq!(requests[1].method, "thread/branch");
    assert_eq!(
        requests[1].params,
        Some(serde_json::json!({"threadId":source,"fromTurnId":"saved-1"}))
    );
    assert_eq!(requests[2].method, "commands/list");
}

#[tokio::test]
async fn pi_rename_updates_current_title_without_sending_a_turn() {
    let client = RecordingClient::new();
    let server = Arc::new(AppServer::new(Arc::new(
        Runtime::fake().expect("fake runtime"),
    )));
    let mut app =
        test_app_with_client(client.clone(), server).with_agent_backend(AgentBackendChoice::Pi);
    assert!(
        app.command_catalog
            .iter()
            .any(|command| command.name == "rename")
    );
    let thread_id = app.thread_id.clone();
    app.run_slash_command_invocation("rename".into(), "  Release planning  ".into())
        .await;
    assert_eq!(app.thread_title.as_deref(), Some("Release planning"));
    let requests = client.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, "thread/rename");
    assert_eq!(
        requests[0].params,
        Some(serde_json::json!({"threadId":thread_id,"name":"Release planning"}))
    );
}

#[test]
fn swarm_mode_on_does_not_prefix_reminder_client_side() {
    // Persistent swarm mode injects the reminder server-side now, so the
    // submitted message stays exactly as typed (no client-side prefix).
    let mut app = test_app();
    app.swarm_mode = true;
    app.composer.insert_str("split this across files");
    let pending = app.take_prepared_prompt().expect("prepared prompt");
    assert_eq!(pending.message, "split this across files");
    assert!(!pending.message.contains("agent_swarm"));
    assert_eq!(pending.display, "split this across files");
}

#[test]
fn swarm_mode_off_leaves_prompt_unchanged() {
    let mut app = test_app();
    app.composer.insert_str("hello world");
    let pending = app.take_prepared_prompt().expect("prepared prompt");
    assert_eq!(pending.message, "hello world");
    assert!(!pending.message.contains("agent_swarm"));
}

#[test]
fn active_agent_mode_label_is_agent_swarm_when_on() {
    let mut app = test_app();
    assert_eq!(app.active_agent_mode_label(), None);
    app.swarm_mode = true;
    // Shown next to the policy/security mode, e.g. "Bypass - Agent Swarm".
    assert_eq!(app.active_agent_mode_label(), Some("Agent Swarm"));
    app.swarm_mode = false;
    assert_eq!(app.active_agent_mode_label(), None);
}

#[test]
fn active_agent_mode_label_includes_ultra() {
    let mut app = test_app();
    app.ultra_mode = true;
    assert_eq!(app.active_agent_mode_label(), Some("Ultra"));
    app.swarm_mode = true;
    assert_eq!(app.active_agent_mode_label(), Some("Ultra · Agent Swarm"));
    app.ultra_mode = false;
    assert_eq!(app.active_agent_mode_label(), Some("Agent Swarm"));
}

#[tokio::test]
async fn dollar_opens_skill_mention_popup() {
    let mut app = test_app();
    app.composer.insert_str("$");
    app.update_mention_popup(false).await;
    assert!(
        app.mention.popup.is_some(),
        "typing $ should open a mention popup"
    );
    let skills = app.skills_list().await.map(|r| r.skills.len()).unwrap_or(0);
    let matches = app.mention_matches();
    assert!(
        matches.is_some(),
        "expected skill matches after $ (skills/list returned {skills} skills)"
    );
    let (kind, items, _) = matches.unwrap();
    assert_eq!(kind, mention::MentionKind::Skill);
    assert!(!items.is_empty(), "skill popup should list skills");
}

#[tokio::test]
async fn at_opens_file_mention_popup() {
    let mut app = test_app();
    app.composer.insert_str("@");
    app.update_mention_popup(false).await;
    assert!(
        app.mention.popup.is_some(),
        "typing @ should open a file mention popup"
    );
}

#[tokio::test]
async fn rejected_turn_start_is_visible_and_preserves_retry_input() {
    let mut client = RecordingClient::new();
    client.response_error = Some(roder_protocol::JsonRpcError {
        code: -32000,
        message: "thread is already running".to_string(),
        data: None,
    });
    let server = Arc::new(AppServer::new(Arc::new(Runtime::fake().unwrap())));
    let mut app = test_app_with_client(client, server);
    let pending = PendingPrompt::with_images("follow up", "follow up", Vec::new());
    app.start_prepared_prompt(pending.clone()).await;
    tokio::time::timeout(Duration::from_secs(1), async {
        while !app.pending_turn_requests[0].handle.is_finished() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    assert!(app.finish_turn_requests_if_ready().await);
    assert!(app.pending_turn_requests.is_empty());
    assert_eq!(
        app.last_user_prompt.as_ref().map(|p| &p.message),
        Some(&pending.message)
    );
    let text = rendered_timeline_text(&mut app);
    assert!(text.contains("turn/start failed: thread is already running"));
    assert!(text.contains("/retry"));
    assert!(app.active_turn_id.is_none());
}

#[tokio::test]
async fn rejected_steer_clears_only_its_stale_turn_and_keeps_followup_for_retry() {
    for newer_turn in [false, true] {
        let mut client = RecordingClient::new();
        client.response_error = Some(roder_protocol::JsonRpcError {
            code: -32000,
            message: "no active turn to steer".to_string(),
            data: None,
        });
        let server = Arc::new(AppServer::new(Arc::new(Runtime::fake().unwrap())));
        let mut app = test_app_with_client(client, server);
        app.active_turn_id = Some("finished-turn".to_string());
        let pending = PendingPrompt::with_images("next task", "next task", Vec::new());
        app.steer_prepared_prompt(pending.clone());
        if newer_turn {
            app.active_turn_id = Some("newer-turn".to_string());
        }
        tokio::time::timeout(Duration::from_secs(1), async {
            while !app.pending_turn_requests[0].handle.is_finished() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();

        assert!(app.finish_turn_requests_if_ready().await);
        assert_eq!(
            app.active_turn_id.as_deref(),
            newer_turn.then_some("newer-turn")
        );
        assert_eq!(
            app.last_user_prompt.as_ref().map(|p| &p.message),
            Some(&pending.message)
        );
        assert!(rendered_timeline_text(&mut app).contains("turn/steer failed"));
    }
}

#[tokio::test]
async fn accepted_turn_request_does_not_resurrect_a_completed_turn() {
    let client = RecordingClient::new();
    let server = Arc::new(AppServer::new(Arc::new(Runtime::fake().unwrap())));
    let mut app = test_app_with_client(client, server);
    app.start_prepared_prompt(PendingPrompt::with_images("hello", "hello", Vec::new()))
        .await;
    tokio::time::timeout(Duration::from_secs(1), async {
        while !app.pending_turn_requests[0].handle.is_finished() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    app.prompt_admission
        .note_completed("thread-test", "turn-recorded");
    assert!(app.finish_turn_requests_if_ready().await);
    assert!(app.active_turn_id.is_none());
    assert!(app.pending_turn_requests.is_empty());
}

#[tokio::test]
async fn start_prepared_prompt_omits_model_fields_for_routeable_defaults() {
    let client = RecordingClient::new();
    let server = Arc::new(AppServer::new(Arc::new(
        Runtime::fake().expect("fake runtime"),
    )));
    let mut app = test_app_with_client(client.clone(), server);
    app.provider = "mock".to_string();
    app.model = "gpt-5.5".to_string();
    app.reasoning_effort = "low".to_string();

    app.start_prepared_prompt(PendingPrompt::with_images(
        "find refactor opportunities",
        "find refactor opportunities",
        Vec::new(),
    ))
    .await;

    let request = client.next_request().await;
    assert_eq!(request.method, "turn/start");
    let params = request.params.expect("turn/start params");
    assert_eq!(params["threadId"], "thread-test");
    assert!(params.get("modelProvider").is_none());
    assert!(params.get("model").is_none());
    assert!(params.get("reasoning").is_none());
    assert!(params.get("developerContext").is_none());
}

#[tokio::test]
async fn flash_pins_thread_policy_and_blocks_permission_changes() {
    let client = RecordingClient::new();
    let server = Arc::new(AppServer::new(Arc::new(Runtime::fake().unwrap())));
    let mut app = test_app_with_client(client.clone(), server);
    app.flash = true;
    app.policy_mode = PolicyMode::Bypass;
    assert!(app.prepare_thread_policy("resumed").await);
    app.cycle_policy_mode().await;
    app.set_default_mode(PolicyMode::Default).await;
    app.open_settings_submenu();
    assert!(
        !app.provider_menu_items
            .iter()
            .any(|item| matches!(item, ProviderMenuItem::DefaultMode(_)))
    );
    assert_eq!(app.policy_mode, PolicyMode::Bypass);
    let requests = client.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, "thread/set_mode");
    let params = requests[0].params.as_ref().unwrap();
    assert_eq!(params["threadId"], "resumed");
    assert_eq!(params["mode"], "bypass");
}

#[tokio::test]
async fn native_rendering_context_is_separate_from_user_input_and_scoped_to_roder() {
    for backend in [AgentBackendChoice::Roder, AgentBackendChoice::ClaudeCode] {
        let client = RecordingClient::new();
        let server = Arc::new(AppServer::new(Arc::new(Runtime::fake().unwrap())));
        let mut app = test_app_with_client(client.clone(), server).with_agent_backend(backend);
        let (mut surface, port) = NativeSurface::new();
        surface.supports_a2ui = true;
        let prompt = "Chart latency before and after";
        for event in [
            Event::Paste(prompt.into()),
            Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        ] {
            port.input.send(NativeInput::Event(event)).unwrap();
        }
        let request = tokio::select! {
            result = app.run_native(&mut surface, TuiRunOptions::default()) => panic!("early exit: {result:?}"),
            request = async {
                let mode = client.next_request().await;
                assert_eq!(mode.method, "thread/set_mode");
                let params = mode.params.unwrap();
                assert_eq!(params["threadId"], "thread-test");
                assert_eq!(params["mode"], "bypass");
                client.requests.lock().unwrap().remove(0);
                client.next_request().await
            } => request,
        };
        assert_eq!(request.method, "turn/start");
        let params = request.params.unwrap();
        assert_eq!(params["policyMode"], "bypass");
        assert_eq!(params["input"][0]["text"], prompt);
        assert!(params.get("developerContext").is_none());
        assert_eq!(
            params.get("supportsA2ui").and_then(|v| v.as_bool()),
            (backend == AgentBackendChoice::Roder).then_some(true)
        );
    }
}
