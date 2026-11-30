use super::*;
use roder_api::marketplace::{
    InstalledPluginRecord, MarketplaceInstallState, PluginIdentityKey, variant_key,
};
use roder_api::workflow::{WorkflowImportRisk, WorkflowSource, WorkflowSourceType};
use std::fs;
use std::sync::Mutex;
use time::OffsetDateTime;

static ENV_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn workflow_import_scanner_finds_repo_conventions_and_redacts_secrets() {
    let repo = fixture_dir("scan");
    fs::create_dir_all(repo.join(".agents/skills/demo")).unwrap();
    fs::create_dir_all(repo.join(".claude/commands")).unwrap();
    fs::create_dir_all(repo.join(".roder/commands")).unwrap();
    fs::create_dir_all(repo.join(".cursor")).unwrap();
    fs::create_dir_all(repo.join(".codex")).unwrap();
    fs::create_dir_all(repo.join(".codex-plugin")).unwrap();
    fs::write(repo.join("AGENTS.md"), "Use repo conventions.").unwrap();
    fs::write(
        repo.join(".agents/skills/demo/SKILL.md"),
        "---\nname: demo\ndescription: Demo skill\n---\nBody",
    )
    .unwrap();
    fs::write(repo.join(".claude/commands/build.md"), "Run build").unwrap();
    fs::write(repo.join(".roder/commands/test.md"), "Run tests").unwrap();
    fs::write(repo.join(".codex/hooks.json"), r#"{"hooks":["cargo fmt"]}"#).unwrap();
    fs::write(
        repo.join(".codex-plugin/plugin.json"),
        r#"{"name":"demo-plugin"}"#,
    )
    .unwrap();
    fs::write(
        repo.join(".cursor/mcp.json"),
        r#"{"mcpServers":{"local":{"command":"node","env":{"API_KEY":"secret"}}}}"#,
    )
    .unwrap();

    let scan = scan_workflow_imports(WorkflowScanOptions::new(&repo));

    assert!(scan.errors.is_empty());
    assert!(scan.items.iter().any(|item| item.title == "AGENTS.md"));
    assert!(
        scan.items
            .iter()
            .any(|item| item.source.source_type == WorkflowSourceType::Skill)
    );
    assert!(
        scan.items
            .iter()
            .any(|item| item.source.source_type == WorkflowSourceType::SlashCommand)
    );
    assert!(
        scan.items
            .iter()
            .any(|item| item.source.source_type == WorkflowSourceType::Hook)
    );
    assert!(
        scan.items
            .iter()
            .any(|item| item.source.source_type == WorkflowSourceType::Plugin)
    );
    let mcp = scan
        .items
        .iter()
        .find(|item| item.source.source_type == WorkflowSourceType::McpServer)
        .unwrap();
    assert!(mcp.command_capable);
    assert!(mcp.approval_required);
    assert_eq!(mcp.preview["env"], "[redacted]");
    assert!(!repo.join(".roder/workflow-imports.json").exists());
}

#[test]
fn invalid_config_reports_error_without_panicking() {
    let repo = fixture_dir("invalid");
    fs::write(repo.join(".mcp.json"), "{ nope").unwrap();

    let scan = scan_workflow_imports(WorkflowScanOptions::new(&repo));

    assert_eq!(scan.items.len(), 0);
    assert_eq!(scan.errors.len(), 1);
    assert!(scan.errors[0].path.ends_with(".mcp.json"));
}

#[test]
fn workflow_import_scanner_surfaces_installed_marketplace_plugins_with_gates() {
    let _guard = ENV_LOCK.lock().unwrap();
    let repo = fixture_dir("installed-plugin-scan");
    let store_path = repo.join("state").join("marketplaces.json");
    let install_path = repo.join("cache").join("cursor-local").join("repo-tools");
    fs::create_dir_all(&install_path).unwrap();
    fs::write(
        install_path.join("install-preview.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "variantKey": "cursor-local:repo-tools",
            "marketplaceId": "cursor-local",
            "pluginId": "repo-tools",
            "manifest": {
                "name": "repo-tools",
                "skills": ["review"],
                "mcpServers": {
                    "repo": {
                        "command": "node",
                        "env": { "API_KEY": "secret" }
                    }
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();
    unsafe {
        std::env::set_var("RODER_MARKETPLACES_PATH", &store_path);
    }
    crate::marketplaces::save_marketplace_store(&crate::marketplaces::MarketplaceStore {
        marketplaces: Vec::new(),
        installed_plugins: vec![InstalledPluginRecord {
            marketplace_id: "cursor-local".to_string(),
            plugin_id: "repo-tools".to_string(),
            identity_key: PluginIdentityKey {
                canonical_slug: "repo-tools".to_string(),
                normalized_name: "repo-tools".to_string(),
                repository: Some("https://github.com/example/repo-tools".to_string()),
                homepage_domain: Some("github.com".to_string()),
                author_name: None,
            },
            variant_key: variant_key("cursor-local", "repo-tools"),
            install_path: install_path.display().to_string(),
            version: None,
            content_hash: Some("hash".to_string()),
            state: MarketplaceInstallState::Installed,
            installed_at: OffsetDateTime::UNIX_EPOCH,
        }],
    })
    .unwrap();

    let mut options = WorkflowScanOptions::new(&repo);
    options.include_user = true;
    let scan = scan_workflow_imports(options);

    let item = scan
        .items
        .iter()
        .find(|item| item.source.name.as_deref() == Some("cursor-local:repo-tools"))
        .expect("installed plugin import item");
    assert_eq!(item.source.source_type, WorkflowSourceType::Plugin);
    assert!(item.command_capable);
    assert!(item.approval_required);
    assert_eq!(item.risk, WorkflowImportRisk::StartsProcess);
    assert_eq!(item.preview["marketplaceId"], "cursor-local");
    assert_eq!(
        item.preview["manifest"]["mcpServers"]["repo"]["env"],
        "[redacted]"
    );

    unsafe {
        std::env::remove_var("RODER_MARKETPLACES_PATH");
    }
}

#[test]
fn enabled_workflow_skill_import_paths_resolve_relative_skill_files() {
    let repo = fixture_dir("enabled-skill-paths");
    let mut item = WorkflowImportItem {
        id: "skill-demo".to_string(),
        title: "demo".to_string(),
        summary: "summary".to_string(),
        source: WorkflowSource {
            source_type: WorkflowSourceType::Skill,
            path: ".agents/skills/demo/SKILL.md".to_string(),
            name: Some("demo".to_string()),
            hash: "hash".to_string(),
            detected_at: OffsetDateTime::UNIX_EPOCH,
        },
        state: WorkflowImportState::Detected,
        risk: WorkflowImportRisk::Passive,
        command_capable: false,
        approval_required: false,
        preview: serde_json::Value::Null,
        conflicts: Vec::new(),
        enabled_at: None,
    };

    assert!(workflow_skill_import_path(&repo, &item).is_none());
    item.state = WorkflowImportState::Enabled;
    let scan = WorkflowImportScan {
        workspace: repo.display().to_string(),
        items: vec![item],
        errors: Vec::new(),
    };

    let paths = enabled_workflow_skill_import_paths(&repo, &scan);
    assert_eq!(paths, vec![repo.join(".agents/skills/demo/SKILL.md")]);
}

fn fixture_dir(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "roder-workflow-import-{name}-{}",
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(&root).unwrap();
    root
}
