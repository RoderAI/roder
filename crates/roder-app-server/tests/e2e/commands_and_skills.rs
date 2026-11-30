use super::*;

#[tokio::test]
async fn commands_list_expand_and_skills_are_deterministic() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);

    let first: CommandsListResult = request(&client, "commands/list", None).await;
    let second: CommandsListResult = request(&client, "commands/list", None).await;
    assert_eq!(
        first
            .commands
            .iter()
            .map(|command| command.name.as_str())
            .collect::<Vec<_>>(),
        second
            .commands
            .iter()
            .map(|command| command.name.as_str())
            .collect::<Vec<_>>()
    );
    assert!(
        first
            .commands
            .iter()
            .any(|command| command.name == "compact")
    );
    let marketplace = first
        .commands
        .iter()
        .find(|command| command.name == "marketplace")
        .expect("missing marketplace slash command");
    assert_eq!(
        marketplace.argument_hint.as_deref(),
        Some("list|install-default|add|remove|refresh|search|show [args]")
    );
    let plugin = first
        .commands
        .iter()
        .find(|command| command.name == "plugin")
        .expect("missing plugin slash command");
    assert_eq!(
        plugin.argument_hint.as_deref(),
        Some("preview|install|install-all|list|disable|uninstall [args]")
    );
    assert!(
        first
            .commands
            .iter()
            .any(|command| command.name == "snapshot")
    );
    let webwright_run = first
        .commands
        .iter()
        .find(|command| command.name == "webwright:run")
        .expect("missing webwright run slash command");
    assert_eq!(
        webwright_run.argument_hint.as_deref(),
        Some("<natural-language web task>")
    );

    let expanded: CommandsExpandResult = rpc_expect_ok(
        &client,
        "commands/expand",
        CommandsExpandParams {
            name: "compact".to_string(),
            arguments: "keep failures".to_string(),
            workspace: None,
        },
    )
    .await;
    assert_eq!(expanded.command.name, "compact");
    assert!(expanded.message.contains("Compact the current thread"));
    assert!(expanded.context_blocks.is_empty());
    let encoded = serde_json::to_string(&expanded).unwrap();
    assert!(!encoded.contains("secret-include-content"));

    let snapshot: CommandsExpandResult = rpc_expect_ok(
        &client,
        "commands/expand",
        CommandsExpandParams {
            name: "snapshot".to_string(),
            arguments: "src/lib.rs".to_string(),
            workspace: None,
        },
    )
    .await;
    assert_eq!(snapshot.command.name, "snapshot");
    assert!(snapshot.message.contains("bound VCS snapshot skill"));
    assert!(snapshot.context_blocks.iter().any(|block| {
        block.text.starts_with("<skill name=\"vcs-snapshot\"") && block.text.contains("VCS status")
    }));

    let webwright: CommandsExpandResult = rpc_expect_ok(
        &client,
        "commands/expand",
        CommandsExpandParams {
            name: "webwright:run".to_string(),
            arguments: "Open the fixture page".to_string(),
            workspace: None,
        },
    )
    .await;
    assert_eq!(webwright.command.name, "webwright:run");
    assert!(webwright.message.contains("Open the fixture page"));
    assert!(webwright.context_blocks.iter().any(|block| {
        block.text.starts_with("<skill name=\"webwright\"")
            && block.text.contains("webwright.prepare_workspace")
    }));

    let webwright_craft: CommandsExpandResult = rpc_expect_ok(
        &client,
        "commands/expand",
        CommandsExpandParams {
            name: "webwright:craft".to_string(),
            arguments: "Download the report for account 123".to_string(),
            workspace: None,
        },
    )
    .await;
    assert_eq!(webwright_craft.command.name, "webwright:craft");
    assert!(webwright_craft.message.contains("argparse"));
    assert!(webwright_craft.message.contains("--help"));
    assert!(webwright_craft.context_blocks.iter().any(|block| {
        block.text.starts_with("<skill name=\"webwright\"") && block.text.contains("--help")
    }));
}

#[tokio::test]
async fn skills_manager_can_disable_commit_and_update_exposure() {
    let _guard = SKILLS_TEST_LOCK.lock().await;
    let _marketplace_guard = MARKETPLACE_TEST_LOCK.lock().await;
    let root =
        std::env::temp_dir().join(format!("roder-skills-manager-e2e-{}", uuid::Uuid::new_v4()));
    let workspace = root.join("workspace");
    std::fs::create_dir_all(&workspace).unwrap();
    let _marketplaces_path =
        EnvVarGuard::set("RODER_MARKETPLACES_PATH", root.join("marketplaces.json"));

    let runtime = Arc::new(Runtime::fake().unwrap());
    runtime
        .set_skills(roder_config::build_skills_registry(&workspace, None))
        .await;
    let client = start_server_with(runtime);

    let listed: SkillsListResult =
        request(&client, "skills/list", Some(serde_json::json!({}))).await;
    let snapshot = listed
        .skills
        .iter()
        .find(|skill| skill.name == "vcs-snapshot")
        .expect("missing built-in VCS snapshot skill");
    assert_eq!(snapshot.exposure, SkillExposure::DirectOnly);

    let updated: SkillsUpdateResult = rpc_expect_ok(
        &client,
        "skills/setExposure",
        SkillsSetExposureParams {
            selector: SkillSelector::Name {
                name: "vcs-snapshot".to_string(),
            },
            exposure: SkillExposure::Global,
        },
    )
    .await;
    assert_eq!(
        updated
            .skills
            .iter()
            .find(|skill| skill.name == "vcs-snapshot")
            .unwrap()
            .exposure,
        SkillExposure::Global
    );

    let updated: SkillsUpdateResult = rpc_expect_ok(
        &client,
        "skills/setEnabled",
        SkillsSetEnabledParams {
            selector: SkillSelector::Name {
                name: "vcs-snapshot".to_string(),
            },
            enabled: false,
        },
    )
    .await;
    assert_eq!(
        updated
            .skills
            .iter()
            .find(|skill| skill.name == "vcs-snapshot")
            .unwrap()
            .activation,
        SkillActivationState::Disabled
    );

    let error = rpc_expect_err(
        &client,
        "commands/expand",
        CommandsExpandParams {
            name: "snapshot".to_string(),
            arguments: String::new(),
            workspace: Some(workspace.display().to_string()),
        },
    )
    .await;
    assert!(error.message.contains("disabled"));
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn commands_run_expands_and_starts_turn() {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();

    let thread_start = start_thread(&client).await;
    let result: CommandsRunResult = rpc_expect_ok(
        &client,
        "commands/run",
        CommandsRunParams {
            thread_id: thread_start.thread.id.clone(),
            name: "init".to_string(),
            arguments: String::new(),
            workspace: None,
        },
    )
    .await;

    assert!(!result.turn_id.is_empty());
    assert_eq!(result.expanded.command.name, "init");
    wait_for_event(&mut events, &thread_start.thread.id, "turn.completed").await;
}
