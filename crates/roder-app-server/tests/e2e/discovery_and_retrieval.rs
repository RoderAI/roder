use super::*;

#[tokio::test]
async fn tools_list_discovers_configured_web_search_without_secret_material() {
    let secret = "secret-tavily-key";
    let registry = build_default_registry(DefaultRegistryConfig {
        web_search: Some(DefaultWebSearchConfig {
            enabled: true,
            tavily: DefaultWebSearchProviderConfig {
                enabled: true,
                api_key: Some(secret.to_string()),
                ..DefaultWebSearchProviderConfig::default()
            },
            ..DefaultWebSearchConfig::default()
        }),
        ..isolated_default_registry_config()
    })
    .unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let tools: ToolsListResult = request(&client, "tools/list", None).await;
    assert!(
        tools.tools.iter().any(|tool| tool.name == "web_search"),
        "tools/list should expose web_search: {:?}",
        tools.tools
    );

    let extensions: ExtensionsListResult = request(&client, "extensions/list", None).await;
    let protocol_text = serde_json::to_string(&(tools, extensions)).unwrap();
    assert!(!protocol_text.contains(secret));
    assert!(!protocol_text.contains("Authorization"));
    assert!(!protocol_text.contains("x-api-key"));
    assert!(!protocol_text.contains("api_key"));
}

#[tokio::test]
async fn discovery_methods_refresh_search_read_promote_list_and_clear() {
    let _guard = DISCOVERY_TEST_LOCK.lock().await;
    let root = std::env::temp_dir().join(format!(
        "roder-discovery-e2e-{}",
        OffsetDateTime::now_utc().unix_timestamp_nanos()
    ));
    let workspace = root.join("workspace");
    let catalog_dir = root.join("catalog");
    let state_dir = root.join("state");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::write(
        workspace.join(".mcp.json"),
        r#"{"mcpServers":{"mcp-local":{"command":"node","env":{"API_KEY":"secret"}}}}"#,
    )
    .unwrap();
    let _catalog_dir = EnvVarGuard::set("RODER_DISCOVERY_CATALOG_DIR", &catalog_dir);
    let _state_dir = EnvVarGuard::set("RODER_DISCOVERY_STATE_DIR", &state_dir);

    let registry = build_default_registry(DefaultRegistryConfig {
        workspace: Some(workspace.clone()),
        ..isolated_default_registry_config()
    })
    .unwrap();
    let runtime = Arc::new(
        Runtime::new(
            registry,
            RuntimeConfig {
                workspace: Some(workspace.display().to_string()),
                ..Default::default()
            },
        )
        .unwrap(),
    );
    let client = start_server_with(runtime);

    let refresh: DiscoveryRefreshResult = request(&client, "discovery/refresh", None).await;
    assert!(refresh.catalog_root.ends_with("catalog"));
    assert!(
        refresh
            .written_files
            .iter()
            .any(|path| path.ends_with("index.json"))
    );
    assert!(
        refresh
            .catalog
            .groups
            .iter()
            .any(|group| group.id == "tools:builtin-coding-tools")
    );

    let groups: DiscoveryGroupsResult = rpc_expect_ok(
        &client,
        "discovery/groups",
        DiscoveryGroupsParams {
            refresh: Some(false),
            limit: Some(50),
        },
    )
    .await;
    let mcp_item = groups
        .groups
        .iter()
        .flat_map(|group| group.items.iter())
        .find(|item| item.name == "mcp-local")
        .expect("mcp discovery item");
    assert_eq!(
        mcp_item.source.auth_state,
        roder_api::discovery::DiscoveryAuthState::Required
    );
    assert!(mcp_item.redaction.redacted);
    assert!(
        mcp_item
            .redaction
            .fields
            .iter()
            .any(|field| field == "$.env")
    );

    let search: DiscoverySearchResult = rpc_expect_ok(
        &client,
        "discovery/search",
        DiscoverySearchParams {
            query: "grep".to_string(),
            refresh: Some(false),
            limit: Some(20),
        },
    )
    .await;
    let grep_item = search
        .items
        .iter()
        .find(|item| item.id == "tool:builtin-coding-tools/grep")
        .expect("grep discovery item");

    let read: DiscoveryReadResult = rpc_expect_ok(
        &client,
        "discovery/read",
        DiscoveryReadParams {
            item_id: grep_item.id.clone(),
            refresh: Some(false),
            start_line: Some(1),
            limit: Some(20),
            promote: Some(true),
            thread_id: Some("thread-discovery".to_string()),
            turn_id: Some("turn-discovery".to_string()),
        },
    )
    .await;
    assert!(read.promoted);
    assert!(read.page.text.contains("\"query\""));
    assert!(read.page.total_lines <= 20 || read.page.truncated);

    let promote: DiscoveryPromoteResult = rpc_expect_ok(
        &client,
        "discovery/promote",
        DiscoveryPromoteParams {
            item_id: grep_item.id.clone(),
            thread_id: "thread-discovery".to_string(),
            turn_id: Some("turn-discovery-2".to_string()),
        },
    )
    .await;
    assert_eq!(
        promote.record.promotion,
        roder_api::discovery::DiscoveryPromotionState::Reused
    );
    assert_eq!(
        promote.record.cache_status,
        roder_api::discovery::DiscoveryCacheStatus::Hit
    );

    let promoted: DiscoveryPromotedListResult = rpc_expect_ok(
        &client,
        "discovery/promoted/list",
        DiscoveryPromotedListParams {
            thread_id: Some("thread-discovery".to_string()),
        },
    )
    .await;
    assert_eq!(promoted.records.len(), 1);

    let cleared: DiscoveryPromotedClearResult = rpc_expect_ok(
        &client,
        "discovery/promoted/clear",
        DiscoveryPromotedClearParams {
            thread_id: Some("thread-discovery".to_string()),
            item_id: Some(grep_item.id.clone()),
        },
    )
    .await;
    assert_eq!(cleared.cleared, 1);

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn retrieval_methods_read_recommendations_metrics_and_promotions() {
    let store: Arc<dyn ThreadStoreFactory> = Arc::new(RecordingThreadStoreFactory::default());
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.thread_store_factory(store);
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = LocalAppClient::new(Arc::new(app_server(runtime.clone())));

    let thread_start = start_thread(&client).await;
    let thread_id = thread_start.thread.id.clone();
    let turn_id = "turn-retrieval".to_string();
    let route_id = "route-retrieval".to_string();
    let timestamp = OffsetDateTime::UNIX_EPOCH;
    let plan = RetrievalRoutePlan {
        route_id: route_id.clone(),
        thread_id: thread_id.clone(),
        turn_id: turn_id.clone(),
        intent: RetrievalIntent::InspectTool,
        recommended: vec![RetrievalRecommendation {
            mode: RetrievalMode::Discovery,
            tool: "discovery.search".to_string(),
            query: "grep".to_string(),
            reason: "tool lookup should start from discovery".to_string(),
            confidence: RetrievalConfidence::High,
            item_id: Some("tool:builtin-coding-tools/grep".to_string()),
        }],
        avoid: Vec::new(),
        timestamp,
    };
    runtime
        .emit(roder_api::events::RoderEvent::RetrievalRoutePlanned(
            RetrievalRoutePlanned { plan },
        ))
        .await;
    runtime
        .emit(roder_api::events::RoderEvent::RetrievalRouteAccepted(
            RetrievalRouteAccepted {
                route_id: route_id.clone(),
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                mode: RetrievalMode::Discovery,
                tool: "discovery.search".to_string(),
                query: "grep".to_string(),
                timestamp,
            },
        ))
        .await;
    runtime
        .emit(roder_api::events::RoderEvent::RetrievalRouteIgnored(
            RetrievalRouteIgnored {
                route_id: route_id.clone(),
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                chosen_tool: "web_search".to_string(),
                recommended_modes: vec![RetrievalMode::Discovery],
                reason: "model picked web for local tool lookup".to_string(),
                timestamp,
            },
        ))
        .await;
    runtime
        .emit(roder_api::events::RoderEvent::RetrievalResultUsed(
            RetrievalResultUsed {
                outcome: RetrievalMeasuredOutcome {
                    route_id: route_id.clone(),
                    mode: RetrievalMode::Discovery,
                    tool: "discovery.search".to_string(),
                    outcome: RetrievalOutcomeKind::Useful,
                    first_useful_path: Some(RetrievalMode::Discovery),
                    discovery_before_tool_use: true,
                    promotion_before_tool_use: false,
                    wrong_tool_family_attempts: 1,
                    result_count: 3,
                    latency_ms: 7,
                    bytes_returned: 512,
                    estimated_tokens_returned: 128,
                },
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                timestamp,
            },
        ))
        .await;
    runtime
        .emit(roder_api::events::RoderEvent::RetrievalPromotionSkipped(
            RetrievalPromotionSkipped {
                route_id,
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                item_id: "tool:builtin-coding-tools/grep".to_string(),
                reason: "already warm-cached".to_string(),
                timestamp,
            },
        ))
        .await;

    let params = Some(
        serde_json::to_value(RetrievalTurnParams {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            limit: Some(10),
        })
        .unwrap(),
    );
    let recommendations: RetrievalRecommendationsResult =
        request(&client, "retrieval/recommendations", params.clone()).await;
    assert_eq!(recommendations.plans.len(), 1);
    assert!(
        recommendations.summary.notes[0].contains("discovery.search"),
        "{:?}",
        recommendations.summary
    );

    let metrics: RetrievalMetricsResult =
        request(&client, "retrieval/metrics", params.clone()).await;
    assert_eq!(metrics.accepted_count, 1);
    assert_eq!(metrics.ignored_count, 1);
    assert_eq!(metrics.outcomes.len(), 1);
    assert_eq!(metrics.outcomes[0].wrong_tool_family_attempts, 1);

    let promoted: RetrievalPromotedResult = request(&client, "retrieval/promoted", params).await;
    assert_eq!(promoted.states.len(), 1);
    assert_eq!(promoted.states[0].state, "skipped");
    assert_eq!(
        promoted.states[0].reason.as_deref(),
        Some("already warm-cached")
    );
}

#[tokio::test]
async fn tools_list_exposes_default_coding_tools() {
    let registry = build_default_registry(isolated_default_registry_config()).unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let tools: ToolsListResult = request(&client, "tools/list", None).await;
    let grep = tools
        .tools
        .iter()
        .find(|tool| tool.name == "grep")
        .expect("tools/list should expose grep");
    let grep_properties = grep.parameters["properties"]
        .as_object()
        .expect("grep parameters should expose object properties");
    assert!(grep_properties.contains_key("regex"));
    assert!(grep_properties.contains_key("case_sensitive"));
    assert!(grep_properties.contains_key("word_boundary"));
    assert_eq!(
        grep_properties["mode"]["enum"],
        serde_json::json!(["auto", "indexed", "scan"])
    );
    let names = tools
        .tools
        .into_iter()
        .map(|tool| tool.name)
        .collect::<Vec<_>>();
    for expected in [
        "read_file",
        "list_files",
        "grep",
        "glob",
        "shell",
        "exec_command",
        "write_stdin",
        "update_plan",
        "get_goal",
        "create_goal",
        "update_goal",
        "request_user_input",
        "write_file",
        "edit",
        "multi_edit",
        "apply_patch",
        "spawn_agent",
        "send_message",
        "agent_message_board",
        "followup_task",
        "wait_agent",
        "list_agents",
        "interrupt_agent",
    ] {
        assert!(
            names.contains(&expected.to_string()),
            "tools/list should expose {expected}: {names:?}"
        );
    }
}

#[tokio::test]
async fn extensions_list_exposes_capability_statuses() {
    let registry = build_default_registry(isolated_default_registry_config()).unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let extensions: ExtensionsListResult = request(&client, "extensions/list", None).await;
    let statuses = extensions
        .capability_statuses
        .get("roder-ext-builtin-coding-tools")
        .expect("missing builtin coding tool capabilities");

    assert!(statuses.iter().any(|status| {
        status.id == "fs.read.workspace" && status.decision == CapabilityDecision::Requested
    }));
    assert!(statuses.iter().any(|status| {
        status.id == "process.spawn.shell" && status.decision == CapabilityDecision::Requested
    }));
}

#[tokio::test]
async fn discovery_catalog_includes_runtime_skills() {
    let _guard = SKILLS_TEST_LOCK.lock().await;
    let _discovery_guard = DISCOVERY_TEST_LOCK.lock().await;
    let root = std::env::temp_dir().join(format!(
        "roder-skills-discovery-e2e-{}",
        uuid::Uuid::new_v4()
    ));
    let workspace = root.join("workspace");
    std::fs::create_dir_all(&workspace).unwrap();
    let _catalog_dir = EnvVarGuard::set("RODER_DISCOVERY_CATALOG_DIR", root.join("catalog"));
    let _state_dir = EnvVarGuard::set("RODER_DISCOVERY_STATE_DIR", root.join("state"));

    let runtime = Arc::new(Runtime::fake().unwrap());
    runtime
        .set_skills(roder_config::build_skills_registry(&workspace, None))
        .await;
    let client = start_server_with(runtime);
    let groups: DiscoveryGroupsResult = request(
        &client,
        "discovery/groups",
        Some(serde_json::json!({ "refresh": true })),
    )
    .await;
    let skills_group = groups
        .groups
        .iter()
        .find(|group| group.id == "skills:registry")
        .expect("skills discovery group");
    let snapshot = skills_group
        .items
        .iter()
        .find(|item| item.name == "vcs-snapshot")
        .expect("snapshot discovery item");
    assert_eq!(snapshot.source.kind, DiscoverySourceKind::Skills);
    assert!(snapshot.tags.contains(&"built-in".to_string()));
    assert!(snapshot.tags.contains(&"direct-only".to_string()));

    let _ = std::fs::remove_dir_all(root);
}
