use super::*;

#[test]
fn provider_options_include_provider_models() {
    let list = ProvidersListResult {
        active_backend: "roder".to_string(),
        active_provider: "mock".to_string(),
        active_model: "mock".to_string(),
        active_reasoning: "medium".to_string(),
        selection_mode: None,
        routing_options: Vec::new(),
        providers: vec![ProviderDescriptor {
            id: "mock".to_string(),
            name: "Mock".to_string(),
            description: Some("Local".to_string()),
            auth_type: ProviderAuthType::None,
            auth_label: None,
            authenticated: true,
            auth_detail: None,
            recommended: false,
            sort_order: 100,
            capabilities: roder_api::inference::InferenceCapabilities::text_only(),
            models: vec![roder_api::inference::ModelDescriptor {
                id: "mock".to_string(),
                name: "Mock".to_string(),
                context_window: Some(123_000),
                default_reasoning: Some("medium".to_string()),
                supported_reasoning: vec![ReasoningEffortDescriptor {
                    effort: "medium".to_string(),
                    description: "Balanced reasoning".to_string(),
                }],
            }],
        }],
    };

    let options = provider_options_from_list(&list);
    assert_eq!(options.len(), 1);
    assert_eq!(options[0].provider_id, "mock");
    assert_eq!(options[0].model_id, "mock");
    assert_eq!(options[0].context_window, Some(123_000));
    assert_eq!(options[0].default_reasoning.as_deref(), Some("medium"));
    assert_eq!(options[0].reasoning_options.len(), 1);
}

#[test]
fn provider_options_include_auto_routing_options() {
    let list = ProvidersListResult {
        active_backend: "roder".to_string(),
        active_provider: "mock".to_string(),
        active_model: "mock".to_string(),
        active_reasoning: "medium".to_string(),
        selection_mode: None,
        routing_options: vec![
            roder_api::inference_routing::InferenceRoutingOptionDescriptor::selectable(
                "test-router:coding",
                "Auto: Coding",
                "test-router",
                roder_api::inference::ModelSelection::roder("mock", "mock"),
            ),
        ],
        providers: vec![ProviderDescriptor {
            id: "mock".to_string(),
            name: "Mock".to_string(),
            description: Some("Local".to_string()),
            auth_type: ProviderAuthType::None,
            auth_label: None,
            authenticated: true,
            auth_detail: None,
            recommended: false,
            sort_order: 100,
            capabilities: roder_api::inference::InferenceCapabilities::text_only(),
            models: Vec::new(),
        }],
    };

    let options = provider_options_from_list(&list);

    assert_eq!(options.len(), 2);
    assert_eq!(
        options[0].routing_option_id.as_deref(),
        Some("test-router:coding")
    );
    assert_eq!(options[0].label, "Auto: Coding");
    assert_eq!(options[0].provider_id, "mock");
    assert_eq!(options[0].model_id, "mock");
}

#[test]
fn provider_menu_starts_with_models_then_submenus() {
    let items = main_provider_menu_items();
    assert!(matches!(items.first(), Some(ProviderMenuItem::Models)));
    assert!(matches!(
        items.get(1),
        Some(ProviderMenuItem::AgentBackends)
    ));
    assert!(matches!(items.get(2), Some(ProviderMenuItem::Providers)));
    assert!(matches!(items.get(3), Some(ProviderMenuItem::Settings)));
    assert!(matches!(items.get(4), Some(ProviderMenuItem::RoadmapMode)));
    assert!(matches!(
        items.get(5),
        Some(ProviderMenuItem::RunnerSettings)
    ));
    assert!(matches!(
        items.get(6),
        Some(ProviderMenuItem::ResumeThreads)
    ));
    assert!(matches!(
        items.get(7),
        Some(ProviderMenuItem::WebSearchSettings)
    ));
    assert!(matches!(
        items.get(8),
        Some(ProviderMenuItem::ImageModelSettings)
    ));
    assert!(matches!(
        items.get(9),
        Some(ProviderMenuItem::SpinnerSettings)
    ));
    assert!(matches!(
        items.get(10),
        Some(ProviderMenuItem::ThemesSettings)
    ));
    assert!(matches!(items.get(11), Some(ProviderMenuItem::McpServers)));
    assert!(matches!(
        items.get(12),
        Some(ProviderMenuItem::MarketplacesSettings)
    ));
}

#[tokio::test]
async fn model_picker_selection_updates_global_default_and_current_thread() {
    let server = Arc::new(AppServer::new(Arc::new(
        Runtime::fake().expect("fake runtime"),
    )));
    let client = LocalAppClient::new(server.clone());
    let workspace_root = std::env::temp_dir();
    let workspace_root = workspace_root.to_string_lossy();
    let (workspace_id, root_id) = create_single_root_workspace(&client, &workspace_root)
        .await
        .unwrap();
    let started: roder_protocol::ThreadStartResult = decode_response(
        client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("thread/start")),
                method: "thread/start".to_string(),
                params: Some(
                    serde_json::to_value(ThreadStartParams {
                        selection: None,
                        model: Some("mock".to_string()),
                        model_provider: Some("mock".to_string()),
                        reasoning: None,
                        workspace_id: workspace_id.clone(),
                        root_id: Some(root_id.clone()),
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
            .await,
    )
    .unwrap();
    let mut app = test_app();
    app.client = client.clone();
    app.thread_id = started.thread.id.clone();

    app.select_provider_model_params(ProviderSelectParams {
        backend: Some("roder".to_string()),
        provider: "mock".to_string(),
        model: Some("alternate-mock-model".to_string()),
        reasoning: Some("none".to_string()),
        thread_id: Some(app.focused_thread_id().to_string()),
    })
    .await;

    let frame = app.native_view_state();
    assert_eq!(frame.model, "alternate-mock-model");
    assert_eq!(frame.reasoning, "none");
    assert!(
        frame.messages.is_empty(),
        "model changes should leave the Flash transcript untouched"
    );

    let initialized: roder_protocol::InitializeResult = decode_response(
        client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("initialize")),
                method: "initialize".to_string(),
                params: None,
            })
            .await,
    )
    .unwrap();
    assert_eq!(initialized.provider, "mock");
    assert_eq!(initialized.model, "alternate-mock-model");

    let next_thread: roder_protocol::ThreadStartResult = decode_response(
        client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("thread/start-next")),
                method: "thread/start".to_string(),
                params: Some(
                    serde_json::to_value(ThreadStartParams {
                        selection: None,
                        model: None,
                        model_provider: None,
                        reasoning: None,
                        workspace_id,
                        root_id: Some(root_id),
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
            .await,
    )
    .unwrap();
    assert_eq!(next_thread.model_provider, "mock");
    assert_eq!(next_thread.model, "alternate-mock-model");
}

#[tokio::test]
async fn a_session_on_its_own_model_changes_only_its_thread() {
    let server = Arc::new(AppServer::new(Arc::new(
        Runtime::fake().expect("fake runtime"),
    )));
    let client = LocalAppClient::new(server);
    let root = std::env::temp_dir();
    let (workspace_id, root_id) = create_single_root_workspace(&client, &root.to_string_lossy())
        .await
        .unwrap();
    let start = serde_json::json!({"workspaceId": workspace_id, "rootId": root_id});
    let started: roder_protocol::ThreadStartResult =
        thread_request(&client, "thread/start", start.clone())
            .await
            .unwrap();
    let mut app = test_app().with_default_model_kept(true);
    app.client = client.clone();
    app.thread_id = started.thread.id.clone();

    app.select_provider_model_params(ProviderSelectParams {
        backend: Some("roder".to_string()),
        provider: "mock".to_string(),
        model: Some("alternate-mock-model".to_string()),
        reasoning: Some("none".to_string()),
        thread_id: Some(app.focused_thread_id().to_string()),
    })
    .await;

    assert_eq!(app.native_view_state().model, "alternate-mock-model");
    let read: roder_protocol::ThreadReadResult = thread_request(
        &client,
        "thread/read",
        serde_json::json!({"threadId": started.thread.id}),
    )
    .await
    .unwrap();
    assert_eq!(read.thread.unwrap().model, "alternate-mock-model");
    let next: roder_protocol::ThreadStartResult = thread_request(&client, "thread/start", start)
        .await
        .unwrap();
    assert_eq!(next.thread.model, started.thread.model);
}

#[test]
fn runner_menu_items_select_runner_providers() {
    let items = runner_menu_items(&RunnersListResult {
        active: Some(roder_protocol::RunnerStatus {
            destination_id: "unix-local".to_string(),
            provider_id: "unix-local".to_string(),
            state: "active".to_string(),
            session_id: None,
        }),
        providers: vec![roder_protocol::RunnerProviderDescriptor {
            provider_id: "unix-local".to_string(),
            capabilities: roder_api::remote_runner::RunnerCapabilities {
                command_exec: true,
                file_read: true,
                file_write: true,
                port_preview: false,
                snapshots: false,
                cancellation: true,
                artifact_export: false,
                mounts: Default::default(),
                pausable: false,
                detachable: false,
            },
            setup_hint: None,
        }],
    });

    assert!(matches!(
        &items[0],
        ProviderMenuItem::Runner {
            destination_id,
            provider_id,
            label
        } if destination_id == "unix-local"
            && provider_id == "unix-local"
            && label.contains("(active)")
            && label.contains("commands")
            && label.contains("cancel")
    ));
    assert!(matches!(items.last(), Some(ProviderMenuItem::Back)));
}

#[test]
fn runner_menu_label_shows_setup_guidance_for_missing_credentials() {
    let label = runner_menu_label(
        &roder_protocol::RunnerProviderDescriptor {
            provider_id: "sprites".to_string(),
            capabilities: roder_api::remote_runner::RunnerCapabilities {
                command_exec: true,
                file_read: false,
                file_write: false,
                port_preview: false,
                snapshots: false,
                cancellation: false,
                artifact_export: false,
                mounts: Default::default(),
                pausable: false,
                detachable: false,
            },
            setup_hint: Some(
                "set SPRITES_TOKEN (or RODER_SPRITES_TOKEN) to run Fly Sprites sandboxes; \
                 see docs/roder-fly-sprites-runner.md"
                    .to_string(),
            ),
        },
        None,
    );

    assert!(label.starts_with("sprites - needs setup: "), "{label}");
    assert!(label.contains("SPRITES_TOKEN"), "{label}");
    // Hints stay compact in the picker.
    assert!(label.len() <= 110, "{label}");
}

#[test]
fn settings_menu_labels_default_modes_for_users() {
    assert_eq!(ProviderMenuItem::Settings.label(), "Settings");
    assert_eq!(
        ProviderMenuItem::DefaultMode(PolicyMode::AcceptAll).label(),
        "Default mode: Accept All"
    );
    assert_eq!(
        ProviderMenuItem::MessageFoldingToggle(false).label(),
        "Fold long messages: off"
    );
    assert_eq!(
        ProviderMenuItem::SearchIndexToggle(true).label(),
        "Instant regex search: on"
    );
    assert_eq!(
        ProviderMenuItem::ShellSettings("bash".to_string()).label(),
        "Shell command shell: bash"
    );
    assert_eq!(ProviderMenuItem::VoiceModelSettings.label(), "Voice model");
    assert_eq!(
        ProviderMenuItem::FileBackedDynamicContextToggle(true).label(),
        "File-backed dynamic context: on"
    );
    assert_eq!(pretty_policy_mode_label(PolicyMode::Default), "Approve");
}

#[test]
fn settings_menu_includes_toggles_before_back() {
    let items = settings_menu_items(TimelineSettings::default(), true, "bash", true);

    assert!(matches!(
        items.get(3),
        Some(ProviderMenuItem::SearchIndexToggle(true))
    ));
    assert!(matches!(
        items.get(4),
        Some(ProviderMenuItem::ShellSettings(shell)) if shell == "bash"
    ));
    assert!(matches!(
        items.get(5),
        Some(ProviderMenuItem::VoiceModelSettings)
    ));
    assert!(matches!(
        items.get(6),
        Some(ProviderMenuItem::FileBackedDynamicContextToggle(true))
    ));
    assert!(matches!(
        items.get(7),
        Some(ProviderMenuItem::MessageFoldingToggle(false))
    ));
    assert!(matches!(
        items.get(8),
        Some(ProviderMenuItem::StreamAnimationSettings(
            StreamAnimation::Ember
        ))
    ));
    assert!(matches!(items.get(9), Some(ProviderMenuItem::Back)));
}

#[test]
fn voice_model_menu_groups_speech_models_by_provider() {
    let items = voice_model_menu_items(&SpeechProvidersListResult {
        providers: vec![roder_protocol::SpeechProviderDescriptor {
            id: "openai-speech".to_string(),
            name: "OpenAI".to_string(),
            description: None,
            auth_type: ProviderAuthType::ApiKey,
            auth_label: Some("OPENAI_API_KEY".to_string()),
            authenticated: true,
            auth_detail: None,
            recommended: true,
            sort_order: 0,
            capabilities: roder_api::speech::SpeechCapabilities::default(),
            models: vec![roder_api::speech::SpeechModelDescriptor {
                id: "gpt-4o-mini-transcribe".to_string(),
                name: "GPT-4o Mini Transcribe".to_string(),
                description: None,
                capabilities: roder_api::speech::SpeechCapabilities::default(),
            }],
        }],
    });

    assert!(matches!(
        items.first(),
        Some(ProviderMenuItem::Section(label)) if label == "OpenAI"
    ));
    assert!(matches!(
        &items[1],
        ProviderMenuItem::VoiceModel(choice)
            if choice.provider_id == "openai-speech"
                && choice.model_id == "gpt-4o-mini-transcribe"
                && choice.label.contains("GPT-4o Mini Transcribe")
    ));
    assert!(matches!(items.last(), Some(ProviderMenuItem::Back)));
}

#[test]
fn themes_submenu_label_matches_theme_id() {
    let item = ProviderMenuItem::Theme("midnight".to_string());
    assert_eq!(item.label(), "midnight");
    assert_eq!(ProviderMenuItem::ThemesSettings.label(), "Themes");
}
