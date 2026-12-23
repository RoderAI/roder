use std::fs;

use crate::loader::load_config_file_from_path;
use crate::*;

#[test]
fn save_default_provider_model_creates_parent_directory() {
    let path = std::env::temp_dir()
        .join(format!("roder-config-test-{}", std::process::id()))
        .join("nested")
        .join("config.toml");
    let _ = fs::remove_file(&path);
    let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());

    save_default_provider_model_to_path(&path, "codex", "gpt-5.5").unwrap();
    let contents = fs::read_to_string(&path).unwrap();
    assert!(contents.contains("backend = \"roder\""));
    assert!(contents.contains("provider = \"codex\""));
    assert!(contents.contains("model = \"roder/codex/gpt-5.5\""));

    let config = load_config_file_from_path(&path).unwrap();
    assert_eq!(
        config.default_model_ref().unwrap(),
        Some(roder_api::ModelRef::roder("codex", "gpt-5.5"))
    );

    let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
}

#[test]
fn save_default_provider_model_preserves_stored_reasoning_preference() {
    let path = std::env::temp_dir().join(format!(
        "roder-config-clear-reasoning-{}.toml",
        std::process::id()
    ));
    fs::write(
        &path,
        "backend = \"roder\"\nprovider = \"codex\"\nmodel = \"roder/codex/gpt-5.5\"\nreasoning = \"high\"\n",
    )
    .unwrap();

    save_default_provider_model_to_path(&path, "opencode", "big-pickle").unwrap();
    let config = load_config_file_from_path(&path).unwrap();

    assert_eq!(config.backend.as_deref(), Some("roder"));
    assert_eq!(config.provider.as_deref(), Some("opencode"));
    assert_eq!(config.model.as_deref(), Some("roder/opencode/big-pickle"));
    assert_eq!(
        config.default_model_ref().unwrap(),
        Some(roder_api::ModelRef::roder("opencode", "big-pickle"))
    );
    assert_eq!(config.reasoning.as_deref(), Some("high"));

    let pi_ref = roder_api::ModelRef::parse("pi/anthropic/claude-sonnet-4-5").unwrap();
    save_default_model_ref_reasoning_to_path(&path, &pi_ref, Some("medium")).unwrap();
    let config = load_config_file_from_path(&path).unwrap();
    assert_eq!(config.backend.as_deref(), Some("pi"));
    assert_eq!(config.provider.as_deref(), Some("anthropic"));
    assert_eq!(
        config.model.as_deref(),
        Some("pi/anthropic/claude-sonnet-4-5")
    );
    assert_eq!(config.default_model_ref().unwrap(), Some(pi_ref));
    assert_eq!(config.reasoning.as_deref(), Some("medium"));

    let _ = fs::remove_file(path);
}

#[test]
fn save_web_search_mode_creates_or_updates_web_search_config() {
    let path = std::env::temp_dir().join(format!(
        "roder-config-web-search-{}.toml",
        std::process::id()
    ));
    let _ = fs::remove_file(&path);

    save_web_search_mode_to_path(&path, "live").unwrap();

    let config = load_config_file_from_path(&path).unwrap();
    assert_eq!(config.web_search.unwrap().mode.as_deref(), Some("live"));
    let _ = fs::remove_file(&path);
}

#[test]
fn save_web_search_external_provider_enables_router_and_provider() {
    let path = std::env::temp_dir().join(format!(
        "roder-config-web-search-external-{}.toml",
        std::process::id()
    ));
    let _ = fs::remove_file(&path);

    save_web_search_external_provider_to_path(
        &path,
        "tavily",
        WebSearchKeyChoice::Save(" tvly-key\n"),
    )
    .unwrap();
    // Choosing the provider again without a key keeps the saved one.
    save_web_search_external_provider_to_path(&path, "tavily", WebSearchKeyChoice::Keep).unwrap();

    let web_search = load_config_file_from_path(&path)
        .unwrap()
        .web_search
        .unwrap();
    assert!(web_search.enabled);
    assert_eq!(web_search.mode.as_deref(), Some("external"));
    assert_eq!(web_search.provider.as_deref(), Some("tavily"));
    assert!(web_search.tavily.enabled);
    assert_eq!(web_search.tavily.api_key.as_deref(), Some("tvly-key"));
    assert!(
        save_web_search_external_provider_to_path(&path, "tavily", WebSearchKeyChoice::Save(" "))
            .is_err()
    );
    let _ = fs::remove_file(&path);

    assert!(
        save_web_search_external_provider_to_path(&path, "nope", WebSearchKeyChoice::Keep).is_err()
    );
    let _ = fs::remove_file(&path);
}

#[test]
fn web_search_router_snapshot_lists_all_providers_and_marks_active() {
    let mut web_search = WebSearchConfig {
        enabled: true,
        mode: Some("external".to_string()),
        provider: Some("tavily".to_string()),
        ..Default::default()
    };
    web_search.tavily.enabled = true;
    web_search.tavily.api_key = Some("secret".to_string());

    let snapshot = web_search.router_snapshot();
    assert!(snapshot.external_enabled);
    assert_eq!(snapshot.external_provider.as_deref(), Some("tavily"));
    let ids: Vec<&str> = snapshot.providers.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, WEB_SEARCH_PROVIDERS.to_vec());
    let tavily = snapshot
        .providers
        .iter()
        .find(|p| p.id == "tavily")
        .unwrap();
    assert!(tavily.active && tavily.enabled && tavily.configured);

    // A non-external mode lists providers but marks none active.
    web_search.mode = Some("cached".to_string());
    let snapshot = web_search.router_snapshot();
    assert!(!snapshot.external_enabled);
    assert!(snapshot.external_provider.is_none());
    assert!(snapshot.providers.iter().all(|p| !p.active));
}

#[test]
fn save_web_search_provider_enabled_toggles_sub_section() {
    let path = std::env::temp_dir().join(format!(
        "roder-config-web-search-enable-{}.toml",
        std::process::id()
    ));
    let _ = fs::remove_file(&path);

    save_web_search_provider_enabled_to_path(&path, "synthetic", true).unwrap();
    let web_search = load_config_file_from_path(&path)
        .unwrap()
        .web_search
        .unwrap();
    assert!(web_search.synthetic.enabled);
    // Enabling a provider does not switch the active router.
    assert!(web_search.mode.is_none());
    assert!(web_search.provider.is_none());

    save_web_search_provider_enabled_to_path(&path, "synthetic", false).unwrap();
    assert!(
        !load_config_file_from_path(&path)
            .unwrap()
            .web_search
            .unwrap()
            .synthetic
            .enabled
    );
    let _ = fs::remove_file(&path);

    assert!(save_web_search_provider_enabled_to_path(&path, "nope", true).is_err());
    let _ = fs::remove_file(&path);
}

#[test]
fn web_search_status_reports_where_the_key_comes_from() {
    let status = |web_search: &WebSearchConfig| {
        web_search
            .router_snapshot()
            .providers
            .into_iter()
            .find(|status| status.id == "tavily")
            .unwrap()
    };
    // PATH stands in for a key variable that is set.
    let mut web_search = WebSearchConfig::default();
    web_search.tavily.api_key_env = Some("PATH".to_string());
    let from_env = status(&web_search);
    assert_eq!(from_env.api_key_env.as_deref(), Some("PATH"));
    assert!(from_env.configured && from_env.api_key_env_set && !from_env.api_key_saved);

    web_search
        .use_external_provider("tavily", WebSearchKeyChoice::Save("secret"))
        .unwrap();
    let saved = status(&web_search);
    assert!(saved.configured && saved.api_key_env_set && saved.api_key_saved);

    web_search
        .use_external_provider("tavily", WebSearchKeyChoice::Environment)
        .unwrap();
    assert_eq!(web_search.tavily.api_key, None);
    assert_eq!(web_search.tavily.api_key_env.as_deref(), Some("PATH"));

    web_search.tavily.api_key_env = Some("RODER_TEST_DEFINITELY_UNSET_KEY_ENV".to_string());
    let missing = status(&web_search);
    assert!(!missing.configured && !missing.api_key_env_set && missing.active);
}

#[test]
fn save_search_index_enabled_creates_or_updates_search_index_config() {
    let path = std::env::temp_dir().join(format!(
        "roder-config-search-index-{}.toml",
        std::process::id()
    ));
    let _ = fs::remove_file(&path);

    save_search_index_enabled_to_path(&path, false).unwrap();

    let config = load_config_file_from_path(&path).unwrap();
    assert!(!config.search_index.unwrap().enabled);
    let _ = fs::remove_file(&path);
}

#[test]
fn save_default_policy_mode_creates_or_updates_policy_modes_config() {
    let path = std::env::temp_dir().join(format!(
        "roder-config-policy-mode-{}.toml",
        std::process::id()
    ));
    let _ = fs::remove_file(&path);

    save_default_policy_mode_to_path(&path, "accept_edits").unwrap();

    let config = load_config_file_from_path(&path).unwrap();
    assert_eq!(
        config
            .policy_modes
            .and_then(|policy| policy.default)
            .as_deref(),
        Some("accept_edits")
    );
    let _ = fs::remove_file(&path);
}

#[test]
fn save_provider_api_key_creates_provider_config() {
    let path = std::env::temp_dir().join(format!(
        "roder-config-provider-key-{}.toml",
        std::process::id()
    ));
    let _ = fs::remove_file(&path);

    save_provider_api_key_to_path(&path, "opencode", "sk-test").unwrap();

    let config = load_config_file_from_path(&path).unwrap();
    assert_eq!(
        config
            .providers
            .get("opencode")
            .and_then(|provider| provider.api_key.as_deref()),
        Some("sk-test")
    );
    let _ = fs::remove_file(&path);
}

#[test]
fn save_skills_config_creates_canonical_skills_table() {
    let path =
        std::env::temp_dir().join(format!("roder-config-skills-{}.toml", std::process::id()));
    let _ = fs::remove_file(&path);
    let mut skills = roder_skills::SkillsConfig::default();
    skills.upsert_rule(
        roder_api::skills::SkillSelector::Name {
            name: "commit".to_string(),
        },
        |rule| {
            rule.set_enabled(false);
            rule.set_exposure(roder_api::skills::SkillExposure::Global);
        },
    );

    save_skills_config_to_path(&path, &skills).unwrap();

    let saved_text = fs::read_to_string(&path).unwrap();
    assert!(saved_text.contains("[[skills.config]]"));
    assert!(saved_text.contains("name = \"commit\""));
    let config = load_config_file_from_path(&path).unwrap();
    assert_eq!(config.skills.unwrap(), skills);
    let _ = fs::remove_file(&path);
}
