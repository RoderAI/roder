use roder_api::catalog::PROVIDER_MOCK;
use roder_api::extension::{ExtensionRegistry, ProvidedService};
use roder_ext_inference_router::LOCAL_INFERENCE_ROUTER_ID;

use crate::providers::local_inference_router_config;
use crate::stores::roder_home_dir;
use crate::test_config;
use crate::{DefaultRegistryConfig, build_default_registry};

#[test]
fn default_registry_without_keys_has_mock_provider() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();
    assert!(registry.inference_engine(PROVIDER_MOCK).is_some());
}

#[cfg(feature = "speech")]
#[test]
fn default_registry_installs_speech_transcribers_without_keys() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();

    assert!(registry.speech_transcriber("openai-speech").is_some());
    assert!(registry.speech_transcriber("google-speech").is_some());
}

#[cfg(feature = "embeddings")]
#[test]
fn default_registry_installs_google_embedding_provider_without_keys() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();

    assert!(
        registry
            .embedding_providers
            .iter()
            .any(|provider| provider.descriptor().id == "google")
    );
}

#[cfg(feature = "embeddings")]
#[test]
fn default_registry_installs_zeroentropy_embedding_provider_without_keys() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();

    assert!(
        registry
            .embedding_providers
            .iter()
            .any(|provider| provider.descriptor().id == "zeroentropy")
    );
}

#[cfg(feature = "images")]
#[test]
fn default_registry_installs_image_generation_providers_without_keys() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();

    let openai = registry
        .media_generator("openai")
        .expect("openai image provider installed");
    assert!(openai.descriptor().supports_images);
    assert!(
        openai
            .descriptor()
            .image_models
            .iter()
            .any(|model| model.id == "gpt-image-2.5-flare" && model.is_default)
    );

    let google = registry
        .media_generator("google")
        .expect("google image provider installed");
    assert_eq!(
        google.descriptor().default_model.as_deref(),
        Some("gemini-3.1-flash-image")
    );
    assert!(
        registry
            .provided_services()
            .contains(&ProvidedService::MediaGenerator("openai".to_string()))
    );
}

#[test]
fn default_registry_installs_git_vcs_provider() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();

    assert!(registry.version_control_provider("git").is_some());
    assert!(
        registry
            .provided_services()
            .contains(&ProvidedService::VersionControlProvider("git".to_string()))
    );
}

#[cfg(feature = "webwright")]
#[test]
fn default_registry_installs_webwright_task_and_tools() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();

    assert!(
        registry
            .provided_services()
            .contains(&ProvidedService::TaskExecutor(
                "webwright.browser_task".to_string()
            ))
    );
    assert!(
        registry
            .provided_services()
            .contains(&ProvidedService::ToolProvider("webwright".to_string()))
    );
}

#[cfg(feature = "runner-sprites")]
#[test]
fn default_registry_installs_sprites_runner_without_credentials() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();

    assert!(
        registry
            .remote_runner_providers
            .iter()
            .any(|provider| provider.id() == "sprites")
    );
    assert!(
        registry
            .provided_services()
            .contains(&ProvidedService::RemoteRunnerProvider(
                "sprites".to_string()
            ))
    );
}

#[test]
fn default_registry_installs_fork_providers() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();
    let git = registry
        .fork_provider("git-worktree")
        .expect("git-worktree fork provider registered");
    assert!(git.descriptor().capabilities.create);
    let rift = registry
        .fork_provider("rift")
        .expect("rift fork provider registered");
    assert!(rift.descriptor().capabilities.copy_on_write);
}

#[test]
fn default_registry_installs_the_github_review_publisher() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();
    let publisher = registry
        .review_publisher("github")
        .expect("github review publisher registered");
    let capabilities = publisher.descriptor().capabilities;
    assert!(capabilities.inline_comments);
    assert!(capabilities.dry_run);
}

#[cfg(feature = "browser-use")]
#[test]
fn browser_use_provider_is_opt_in() {
    let has_browser_use = |registry: &roder_api::extension::ExtensionRegistry| {
        registry
            .manifests
            .iter()
            .any(|manifest| manifest.id == "roder-ext-browser-use")
    };
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();
    assert!(!has_browser_use(&registry));

    let registry = build_default_registry(DefaultRegistryConfig {
        browser_use: Some(roder_config::BrowserUseConfig::default()),
        ..Default::default()
    })
    .unwrap();
    assert!(!has_browser_use(&registry), "present but not enabled");

    let registry = build_default_registry(DefaultRegistryConfig {
        browser_use: Some(roder_config::BrowserUseConfig {
            enabled: true,
            ..Default::default()
        }),
        ..Default::default()
    })
    .unwrap();
    assert!(has_browser_use(&registry));
}

#[cfg(feature = "browser-use")]
#[test]
fn browser_use_config_takes_resolved_keys_and_defaults_the_package() {
    let config = crate::browser_use_config(
        &roder_config::BrowserUseConfig {
            enabled: true,
            headless: true,
            package: Some("  ".into()),
            uvx: None,
        },
        Some("sk-openai".into()),
        None,
    );
    assert!(config.headless);
    assert_eq!(config.package, roder_ext_browser_use::DEFAULT_PACKAGE);
    assert_eq!(config.openai_api_key.as_deref(), Some("sk-openai"));
    assert!(config.anthropic_api_key.is_none());
}

fn context_provider_ids(registry: &ExtensionRegistry) -> Vec<String> {
    registry
        .context_providers
        .iter()
        .map(|provider| provider.id())
        .collect()
}

#[test]
fn a_host_folder_keeps_roder_data_out_of_the_users_own() {
    let data_dir = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let registry = build_default_registry(DefaultRegistryConfig {
        data_dir: Some(data_dir.path().to_path_buf()),
        workspace: Some(workspace.path().to_path_buf()),
        ..Default::default()
    })
    .unwrap();

    if cfg!(feature = "memory") {
        let ids = context_provider_ids(&registry);
        assert!(ids.iter().any(|id| id == "memory-context"), "{ids:?}");
        assert!(data_dir.path().join("memory").exists());
    }
    assert!(data_dir.path().join("code-index").exists());
}

#[test]
fn memory_knowledge_and_code_index_can_be_left_out() {
    let data_dir = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let registry = build_default_registry(DefaultRegistryConfig {
        data_dir: Some(data_dir.path().to_path_buf()),
        workspace: Some(workspace.path().to_path_buf()),
        memory: false,
        knowledge: false,
        code_index: false,
        ..Default::default()
    })
    .unwrap();

    let ids = context_provider_ids(&registry);
    assert!(!ids.iter().any(|id| id == "memory-context"), "{ids:?}");
    assert!(
        !ids.iter().any(|id| id == "code-index-context-provider"),
        "{ids:?}"
    );
    assert!(!data_dir.path().join("memory").exists());
    assert!(!data_dir.path().join("code-index").exists());
}

#[cfg(feature = "zerolang")]
#[test]
fn default_registry_installs_zerolang_tools_without_zero_binary() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();

    assert!(
        registry
            .provided_services()
            .contains(&ProvidedService::ToolProvider("zerolang".to_string()))
    );
    let mut tool_registry = roder_api::tools::ToolRegistry::default();
    for contributor in &registry.tools {
        contributor.contribute(&mut tool_registry).unwrap();
    }
    let names = tool_registry
        .specs()
        .into_iter()
        .map(|spec| spec.name)
        .collect::<Vec<_>>();
    assert!(names.contains(&"zerolang_edit".to_string()));
    assert!(!names.contains(&"zeolang_edit".to_string()));
}

#[test]
fn default_roder_home_dir_uses_home_roder() {
    if test_config::run_in_child(
        "tests::registry::default_roder_home_dir_uses_home_roder",
        true,
    ) {
        return;
    }
    let rendered = roder_home_dir()
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/");
    assert!(rendered.ends_with("/.roder"));
    assert!(!rendered.ends_with("/w/.roder"));
}

#[test]
fn local_inference_router_config_reads_generic_extension_table_only_for_local_router() {
    let config = local_inference_router_config(Some(roder_config::InferenceRouterConfig {
        enabled: true,
        router: Some(LOCAL_INFERENCE_ROUTER_ID.to_string()),
        profile: Some("coding".to_string()),
        baseline_provider: Some("codex".to_string()),
        baseline_model: Some("gpt-5.5".to_string()),
        extension: serde_json::json!({
            "tiers": {
                "simple": {
                    "provider": "codex",
                    "model": "gpt-5.4-mini",
                    "reasoning": "low"
                }
            }
        }),
    }))
    .unwrap();

    assert!(config.enabled);
    assert_eq!(config.profile.as_deref(), Some("coding"));
    assert_eq!(
        config
            .tiers
            .get("simple")
            .and_then(|tier| tier.model.as_deref()),
        Some("gpt-5.4-mini")
    );

    let custom_config = local_inference_router_config(Some(roder_config::InferenceRouterConfig {
        enabled: true,
        router: Some("custom".to_string()),
        extension: serde_json::json!({ "notLocal": true }),
        ..roder_config::InferenceRouterConfig::default()
    }))
    .unwrap();
    assert!(!custom_config.enabled);
    assert!(custom_config.tiers.is_empty());
}

#[test]
fn default_registry_installs_builtin_coding_tools() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();
    let mut tool_registry = roder_api::tools::ToolRegistry::default();
    for contributor in &registry.tools {
        contributor.contribute(&mut tool_registry).unwrap();
    }
    let names = tool_registry
        .specs()
        .into_iter()
        .map(|spec| spec.name)
        .collect::<Vec<_>>();

    for expected in [
        "read_file",
        "list_files",
        "grep",
        "glob",
        "apply_patch",
        "write_file",
        "edit",
        "multi_edit",
        "task_ledger.update",
        "verification_review",
    ] {
        assert!(
            names.contains(&expected.to_string()),
            "missing builtin coding tool {expected}: {names:?}"
        );
    }
}

#[test]
fn tui_integration_default_registry_installs_tui_surfaces() {
    let registry = build_default_registry(DefaultRegistryConfig::default()).unwrap();
    let status_ids = registry
        .status_segments
        .iter()
        .map(|segment| segment.id.as_str())
        .collect::<Vec<_>>();
    let palette_ids = registry
        .palette_sources
        .iter()
        .map(|source| source.id.as_str())
        .collect::<Vec<_>>();

    for expected in ["mode", "model", "thread", "branch", "usage", "mcp"] {
        assert!(
            status_ids.contains(&expected),
            "missing status segment {expected}: {status_ids:?}"
        );
    }
    for expected in ["commands", "threads", "agents", "models", "modes"] {
        assert!(
            palette_ids.contains(&expected),
            "missing palette source {expected}: {palette_ids:?}"
        );
    }
    let services = registry.provided_services();
    assert!(
        services.iter().any(|service| {
            matches!(service, ProvidedService::StatusSegment(id) if id == "mode")
        })
    );
    assert!(services.iter().any(|service| {
        matches!(service, ProvidedService::PaletteSource(id) if id == "commands")
    }));
}
