use super::*;

#[tokio::test]
async fn marketplace_methods_add_refresh_search_preview_and_install_plugins() {
    let _guard = MARKETPLACE_TEST_LOCK.lock().await;
    let root = std::env::temp_dir().join(format!(
        "roder-marketplace-app-server-{}",
        uuid::Uuid::new_v4()
    ));
    let store_path = root.join("state").join("marketplaces.json");
    let cache_dir = root.join("cache");
    let cursor_marketplace_root = root.join("cursor-marketplace");
    let claude_marketplace_root = root.join("claude-marketplace");
    std::fs::create_dir_all(cursor_marketplace_root.join(".cursor-plugin")).unwrap();
    std::fs::create_dir_all(claude_marketplace_root.join(".claude-plugin")).unwrap();
    std::fs::write(
        cursor_marketplace_root
            .join(".cursor-plugin")
            .join("marketplace.json"),
        serde_json::json!({
            "plugins": [
                {
                    "id": "repo-tools",
                    "name": "Repo Tools",
                    "description": "Repository helper skills",
                    "repository": "https://github.com/example/repo-tools",
                    "tags": ["git", "repo"],
                    "skills": ["review"],
                    "mcp": true
                }
            ]
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        claude_marketplace_root
            .join(".claude-plugin")
            .join("marketplace.json"),
        serde_json::json!({
            "plugins": [
                {
                    "name": "repo-tools-claude",
                    "displayName": "Repo Tools",
                    "description": "Repository helper skills for Claude",
                    "repository": "https://github.com/example/repo-tools",
                    "source": "repo-tools-claude",
                    "skills": ["review"],
                    "tags": ["git", "repo"]
                }
            ]
        })
        .to_string(),
    )
    .unwrap();
    let _marketplaces_path = EnvVarGuard::set("RODER_MARKETPLACES_PATH", &store_path);
    let _cache_dir = EnvVarGuard::set("RODER_MARKETPLACE_CACHE_DIR", &cache_dir);

    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);

    let added: MarketplacesAddResult = rpc_expect_ok(
        &client,
        "marketplaces/add",
        MarketplacesAddParams {
            id: "cursor-local".to_string(),
            kind: Some(roder_api::marketplace::MarketplaceKind::Cursor),
            display_name: "Cursor Local".to_string(),
            source: roder_api::marketplace::MarketplaceSource::LocalPath {
                path: cursor_marketplace_root.display().to_string(),
            },
        },
    )
    .await;
    assert_eq!(added.marketplace.id, "cursor-local");

    let added_claude: MarketplacesAddResult = rpc_expect_ok(
        &client,
        "marketplaces/add",
        MarketplacesAddParams {
            id: "claude-local".to_string(),
            kind: Some(roder_api::marketplace::MarketplaceKind::Claude),
            display_name: "Claude Local".to_string(),
            source: roder_api::marketplace::MarketplaceSource::LocalPath {
                path: claude_marketplace_root.display().to_string(),
            },
        },
    )
    .await;
    assert_eq!(added_claude.marketplace.id, "claude-local");

    let refreshed: MarketplacesRefreshResult = rpc_expect_ok(
        &client,
        "marketplaces/refresh",
        MarketplacesRefreshParams {
            marketplace_id: "cursor-local".to_string(),
        },
    )
    .await;
    assert_eq!(refreshed.plugins.len(), 1);
    assert_eq!(refreshed.plugins[0].plugin_id, "repo-tools");

    let refreshed_claude: MarketplacesRefreshResult = rpc_expect_ok(
        &client,
        "marketplaces/refresh",
        MarketplacesRefreshParams {
            marketplace_id: "claude-local".to_string(),
        },
    )
    .await;
    assert_eq!(refreshed_claude.plugins.len(), 1);
    assert_eq!(refreshed_claude.plugins[0].plugin_id, "repo-tools-claude");

    let search: MarketplacesSearchResult = rpc_expect_ok(
        &client,
        "marketplaces/search",
        MarketplacesSearchParams {
            query: Some("repo".to_string()),
        },
    )
    .await;
    assert_eq!(search.plugins.len(), 1);
    assert_eq!(search.plugins[0].variants.len(), 2);

    let preview: PluginPreviewInstallResult = rpc_expect_ok(
        &client,
        "plugins/preview_install",
        PluginPreviewInstallParams {
            marketplace_id: "cursor-local".to_string(),
            plugin_id: "repo-tools".to_string(),
        },
    )
    .await;
    assert_eq!(preview.preview["displayName"], "Repo Tools");

    let installed: PluginInstallResult = rpc_expect_ok(
        &client,
        "plugins/install",
        PluginInstallParams {
            marketplace_id: "cursor-local".to_string(),
            plugin_id: "repo-tools".to_string(),
        },
    )
    .await;
    assert_eq!(installed.plugin.variant_key, "cursor-local:repo-tools");

    let search_after_install: MarketplacesSearchResult = rpc_expect_ok(
        &client,
        "marketplaces/search",
        MarketplacesSearchParams {
            query: Some("repo".to_string()),
        },
    )
    .await;
    assert_eq!(search_after_install.plugins.len(), 1);
    assert_eq!(search_after_install.plugins[0].variants.len(), 2);
    assert_eq!(
        search_after_install.plugins[0].installed_variants,
        vec!["cursor-local:repo-tools".to_string()]
    );

    let list: PluginListInstalledResult = request(&client, "plugins/list_installed", None).await;
    assert_eq!(list.plugins.len(), 1);
    assert!(cache_dir.join("cursor-local").join("repo-tools").exists());

    let workflow_scan: WorkflowScanResult = rpc_expect_ok(
        &client,
        "workflow/scan",
        WorkflowScanParams {
            workspace: Some(root.display().to_string()),
            include_user: true,
        },
    )
    .await;
    let plugin_import = workflow_scan
        .scan
        .items
        .iter()
        .find(|item| item.source.name.as_deref() == Some("cursor-local:repo-tools"))
        .expect("installed marketplace plugin workflow import");
    assert_eq!(plugin_import.preview["marketplaceId"], "cursor-local");
    assert!(plugin_import.command_capable);
    assert!(plugin_import.approval_required);

    let installed_all: PluginInstallAllVariantsResult = rpc_expect_ok(
        &client,
        "plugins/install_all_variants",
        PluginInstallAllVariantsParams {
            marketplace_id: "cursor-local".to_string(),
            plugin_id: "repo-tools".to_string(),
        },
    )
    .await;
    assert_eq!(installed_all.plugins.len(), 2);
    assert!(
        installed_all
            .plugins
            .iter()
            .any(|plugin| plugin.variant_key == "cursor-local:repo-tools")
    );
    assert!(
        installed_all
            .plugins
            .iter()
            .any(|plugin| plugin.variant_key == "claude-local:repo-tools-claude")
    );

    let disabled: PluginDisableResult = rpc_expect_ok(
        &client,
        "plugins/disable",
        PluginDisableParams {
            variant_key: "claude-local:repo-tools-claude".to_string(),
        },
    )
    .await;
    assert_eq!(
        disabled.plugin.as_ref().map(|plugin| &plugin.state),
        Some(&MarketplaceInstallState::Disabled)
    );

    let uninstalled: PluginUninstallResult = rpc_expect_ok(
        &client,
        "plugins/uninstall",
        PluginUninstallParams {
            variant_key: "claude-local:repo-tools-claude".to_string(),
        },
    )
    .await;
    assert!(uninstalled.removed);

    let removed: MarketplacesRemoveResult = rpc_expect_ok(
        &client,
        "marketplaces/remove",
        MarketplacesRemoveParams {
            marketplace_id: "cursor-local".to_string(),
        },
    )
    .await;
    assert!(removed.removed);

    let marketplaces: MarketplacesListResult = request(&client, "marketplaces/list", None).await;
    assert!(
        !marketplaces
            .marketplaces
            .iter()
            .any(|marketplace| marketplace.id == "cursor-local")
    );
}

#[tokio::test]
async fn marketplace_methods_reject_invalid_sources_and_duplicate_plugins() {
    let _guard = MARKETPLACE_TEST_LOCK.lock().await;
    let root = std::env::temp_dir().join(format!(
        "roder-marketplace-validation-e2e-{}",
        uuid::Uuid::new_v4()
    ));
    let store_path = root.join("state").join("marketplaces.json");
    let cache_dir = root.join("cache");
    let marketplace_root = root.join("cursor-marketplace");
    std::fs::create_dir_all(marketplace_root.join(".cursor-plugin")).unwrap();
    std::fs::write(
        marketplace_root
            .join(".cursor-plugin")
            .join("marketplace.json"),
        serde_json::json!({
            "plugins": [
                {
                    "id": "dupe-tools",
                    "name": "Dupe Tools",
                    "repository": "https://github.com/example/dupe-tools",
                    "source": "dupe-tools-a"
                },
                {
                    "id": "dupe-tools",
                    "name": "Dupe Tools Copy",
                    "repository": "https://github.com/example/dupe-tools-copy",
                    "source": "dupe-tools-b"
                }
            ]
        })
        .to_string(),
    )
    .unwrap();
    let _marketplaces_path = EnvVarGuard::set("RODER_MARKETPLACES_PATH", &store_path);
    let _cache_dir = EnvVarGuard::set("RODER_MARKETPLACE_CACHE_DIR", &cache_dir);

    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);

    let invalid = rpc_expect_err(
        &client,
        "marketplaces/add",
        MarketplacesAddParams {
            id: "bad source".to_string(),
            kind: Some(roder_api::marketplace::MarketplaceKind::Cursor),
            display_name: "Bad Source".to_string(),
            source: roder_api::marketplace::MarketplaceSource::Git {
                url: "ftp://example.test/plugins.git".to_string(),
                ref_name: None,
                catalog_path: None,
            },
        },
    )
    .await;
    assert_eq!(invalid.code, -32602);

    let added: MarketplacesAddResult = rpc_expect_ok(
        &client,
        "marketplaces/add",
        MarketplacesAddParams {
            id: "cursor-validation".to_string(),
            kind: Some(roder_api::marketplace::MarketplaceKind::Cursor),
            display_name: "Cursor Validation".to_string(),
            source: roder_api::marketplace::MarketplaceSource::LocalPath {
                path: marketplace_root.display().to_string(),
            },
        },
    )
    .await;
    assert_eq!(added.marketplace.id, "cursor-validation");

    let duplicate_marketplace = rpc_expect_err(
        &client,
        "marketplaces/add",
        MarketplacesAddParams {
            id: "cursor-validation".to_string(),
            kind: Some(roder_api::marketplace::MarketplaceKind::Cursor),
            display_name: "Cursor Validation Duplicate".to_string(),
            source: roder_api::marketplace::MarketplaceSource::LocalPath {
                path: marketplace_root.display().to_string(),
            },
        },
    )
    .await;
    assert_eq!(duplicate_marketplace.code, -32602);
    assert!(
        duplicate_marketplace
            .message
            .contains("duplicate marketplace")
    );

    let duplicate_plugin = rpc_expect_err(
        &client,
        "marketplaces/refresh",
        MarketplacesRefreshParams {
            marketplace_id: "cursor-validation".to_string(),
        },
    )
    .await;
    assert_eq!(duplicate_plugin.code, -32000);
    assert!(duplicate_plugin.message.contains("duplicate plugin"));
}

#[tokio::test]
async fn marketplace_refresh_and_search_skip_unsupported_plugin_sources() {
    let _guard = MARKETPLACE_TEST_LOCK.lock().await;
    let root = std::env::temp_dir().join(format!(
        "roder-marketplace-unsupported-e2e-{}",
        uuid::Uuid::new_v4()
    ));
    let store_path = root.join("state").join("marketplaces.json");
    let cache_dir = root.join("cache");
    let claude_marketplace_root = root.join("claude-marketplace");
    std::fs::create_dir_all(claude_marketplace_root.join(".claude-plugin")).unwrap();
    std::fs::write(
        claude_marketplace_root
            .join(".claude-plugin")
            .join("marketplace.json"),
        serde_json::json!({
            "plugins": [
                {
                    "name": "repo-tools-claude",
                    "displayName": "Repo Tools",
                    "description": "Repository helper skills for Claude",
                    "repository": "https://github.com/example/repo-tools",
                    "source": "repo-tools-claude",
                    "skills": ["review"],
                    "tags": ["git", "repo"]
                },
                {
                    "name": "apple-xcode-agent",
                    "displayName": "Apple Xcode Agent",
                    "description": "Command-sourced macOS plugin",
                    "source": {
                        "source": "command",
                        "command": "xcrun agent plugin path"
                    }
                }
            ]
        })
        .to_string(),
    )
    .unwrap();
    let _marketplaces_path = EnvVarGuard::set("RODER_MARKETPLACES_PATH", &store_path);
    let _cache_dir = EnvVarGuard::set("RODER_MARKETPLACE_CACHE_DIR", &cache_dir);

    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);

    let added: MarketplacesAddResult = rpc_expect_ok(
        &client,
        "marketplaces/add",
        MarketplacesAddParams {
            id: "claude-mixed".to_string(),
            kind: Some(roder_api::marketplace::MarketplaceKind::Claude),
            display_name: "Claude Mixed".to_string(),
            source: roder_api::marketplace::MarketplaceSource::LocalPath {
                path: claude_marketplace_root.display().to_string(),
            },
        },
    )
    .await;
    assert_eq!(added.marketplace.id, "claude-mixed");

    let refreshed: MarketplacesRefreshResult = rpc_expect_ok(
        &client,
        "marketplaces/refresh",
        MarketplacesRefreshParams {
            marketplace_id: "claude-mixed".to_string(),
        },
    )
    .await;
    assert_eq!(refreshed.plugins.len(), 1);
    assert_eq!(refreshed.plugins[0].plugin_id, "repo-tools-claude");

    let search: MarketplacesSearchResult = rpc_expect_ok(
        &client,
        "marketplaces/search",
        MarketplacesSearchParams { query: None },
    )
    .await;
    assert_eq!(search.plugins.len(), 1);
    assert_eq!(search.plugins[0].variants.len(), 1);
    assert_eq!(search.plugins[0].variants[0].plugin_id, "repo-tools-claude");
}
