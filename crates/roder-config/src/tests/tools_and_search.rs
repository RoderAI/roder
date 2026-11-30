use std::path::Path;

use crate::loader::load_config_file_from_path;
use crate::overlay::apply_env_overrides_with;
use crate::*;

use super::temp_config_path;

#[test]
fn deserializes_commands_config_and_env_overrides() {
    let config: Config = toml::from_str(
        r#"
        [commands]
        enabled = true
        user_dir = "~/.roder/commands"
        workspace_dir = ".roder/commands"
        allow_shell_includes = false
        allow_url_includes = false
        allowed_url_hosts = ["example.com"]
        include_timeout_seconds = 7
        max_include_bytes = 4096
        live_reload = true
        "#,
    )
    .unwrap();

    let commands = config.commands.unwrap();
    assert!(commands.enabled);
    assert_eq!(
        commands.workspace_dir.as_deref(),
        Some(Path::new(".roder/commands"))
    );
    assert_eq!(commands.allowed_url_hosts, vec!["example.com".to_string()]);
    assert_eq!(commands.include_timeout_seconds, Some(7));

    let mut config = Config::default();
    apply_env_overrides_with(&mut config, |key| match key {
        "RODER_COMMANDS_DISABLED" => Some("true".to_string()),
        "RODER_COMMANDS_ALLOW_SHELL" => Some("true".to_string()),
        "RODER_COMMANDS_ALLOW_URL" => Some("true".to_string()),
        _ => None,
    });
    let commands = config.commands.unwrap();
    assert!(!commands.enabled);
    assert!(commands.allow_shell_includes);
    assert!(commands.allow_url_includes);
}

#[test]
fn deserializes_tools_shell_and_env_override() {
    let config: Config = toml::from_str(
        r#"
        [tools]
        path_scope = "workspace"
        shell = "zsh"
        allowlist = ["zerolang_check", "zerolang_edit"]
        "#,
    )
    .unwrap();

    let tools = config.tools.unwrap();
    assert_eq!(tools.path_scope, "workspace");
    assert_eq!(tools.shell.as_deref(), Some("zsh"));
    assert_eq!(tools.allowlist, ["zerolang_check", "zerolang_edit"]);

    let mut config = Config::default();
    apply_env_overrides_with(&mut config, |key| match key {
        "RODER_TOOLS_SHELL" => Some("/bin/bash".to_string()),
        _ => None,
    });

    assert_eq!(config.tools.unwrap().shell.as_deref(), Some("/bin/bash"));
}

#[test]
fn save_tools_shell_persists_tools_section() {
    let path = temp_config_path("tools-shell");
    save_tools_shell_to_path(&path, "bash").unwrap();

    let saved = load_config_file_from_path(&path).unwrap();
    assert_eq!(saved.tools.unwrap().shell.as_deref(), Some("bash"));

    let _ = std::fs::remove_file(path);
}

#[test]
fn deserializes_search_index_config_and_env_overrides() {
    let config: Config = toml::from_str(
        r#"
        [search_index]
        enabled = true
        max_file_bytes = 2097152
        ignored_globs = ["vendor/**", "*.min.js"]
        rebuild_concurrency = 8
        max_index_bytes = 10485760
        "#,
    )
    .unwrap();

    let search_index = config.search_index.unwrap();
    assert!(search_index.enabled);
    assert_eq!(search_index.max_file_bytes, Some(2_097_152));
    assert_eq!(
        search_index.ignored_globs,
        vec!["vendor/**".to_string(), "*.min.js".to_string()]
    );
    assert_eq!(search_index.rebuild_concurrency, Some(8));
    assert_eq!(search_index.max_index_bytes, Some(10_485_760));

    let mut config = Config::default();
    apply_env_overrides_with(&mut config, |key| match key {
        "RODER_SEARCH_INDEX_DISABLED" => Some("true".to_string()),
        "RODER_SEARCH_INDEX_MAX_FILE_BYTES" => Some("4096".to_string()),
        _ => None,
    });
    let search_index = config.search_index.unwrap();
    assert!(!search_index.enabled);
    assert_eq!(search_index.max_file_bytes, Some(4096));
}

#[test]
fn deserializes_notifications_config_and_env_overrides() {
    let config: Config = toml::from_str(
        r#"
        [notifications]
        enabled = true
        kinds = ["needs_input", "task_failed"]
        live_notifications = true

        [notifications.terminal]
        enabled = false

        [notifications.desktop]
        enabled = true
        "#,
    )
    .unwrap();

    let notifications = config.notifications.unwrap();
    assert!(notifications.enabled);
    assert_eq!(
        notifications.kinds,
        vec!["needs_input".to_string(), "task_failed".to_string()]
    );
    assert!(!notifications.terminal.enabled);
    assert!(notifications.desktop.enabled);
    assert!(notifications.live_notifications);

    let mut config = Config::default();
    apply_env_overrides_with(&mut config, |key| match key {
        "RODER_NOTIFICATIONS_DISABLED" => Some("true".to_string()),
        "RODER_NOTIFY_TERMINAL" => Some("false".to_string()),
        "RODER_NOTIFY_DESKTOP" => Some("true".to_string()),
        "RODER_NOTIFY_KINDS" => Some("needs_input,task_completed".to_string()),
        "RODER_LIVE_NOTIFICATIONS" => Some("true".to_string()),
        _ => None,
    });
    let notifications = config.notifications.unwrap();
    assert!(!notifications.enabled);
    assert!(!notifications.terminal.enabled);
    assert!(notifications.desktop.enabled);
    assert_eq!(
        notifications.kinds,
        vec!["needs_input".to_string(), "task_completed".to_string()]
    );
    assert!(notifications.live_notifications);
}

#[test]
fn deserializes_web_search_config() {
    let config: Config = toml::from_str(
        r#"
        [web_search]
        enabled = true
        mode = "external"
        provider = "tavily"
        namespaced_tools = true
        max_results = 8
        timeout_seconds = 20

        [web_search.tavily]
        enabled = true
        api_key_env = "TAVILY_API_KEY"
        project_env = "TAVILY_PROJECT"
        base_url = "https://api.tavily.com"
        search_depth = "basic"
        "#,
    )
    .unwrap();

    let web_search = config.web_search.unwrap();
    assert!(web_search.enabled);
    assert_eq!(web_search.mode.as_deref(), Some("external"));
    assert_eq!(web_search.provider.as_deref(), Some("tavily"));
    assert!(web_search.namespaced_tools);
    assert_eq!(web_search.max_results, Some(8));
    assert_eq!(
        web_search.tavily.api_key_env.as_deref(),
        Some("TAVILY_API_KEY")
    );
    assert_eq!(
        web_search.tavily.project_env.as_deref(),
        Some("TAVILY_PROJECT")
    );
}

#[test]
fn web_search_mode_env_override_applies_without_mutating_process_env() {
    let mut config = Config::default();

    apply_env_overrides_with(&mut config, |key| match key {
        "RODER_WEB_SEARCH_MODE" => Some("live".to_string()),
        _ => None,
    });

    assert_eq!(config.web_search.unwrap().mode.as_deref(), Some("live"));
}
#[test]
fn tool_search_mode_env_override_applies_without_mutating_process_env() {
    let mut config = Config::default();

    apply_env_overrides_with(&mut config, |key| match key {
        "RODER_TOOL_SEARCH_MODE" => Some("provider_native".to_string()),
        _ => None,
    });

    assert_eq!(
        config.tool_search.unwrap().mode.as_deref(),
        Some("provider_native")
    );
}

#[test]
fn deserializes_tool_search_config() {
    let config: Config = toml::from_str(
        r#"
        [tool_search]
        mode = "provider_native"
        max_catalog_items = 200
        include_mcp = true
        include_skills = false
        fallback_to_explicit_tools = true
        provider_variant = "bm25"

        [providers.openai.tool_search]
        mode = "provider_native"

        [models."roder/openai/gpt-5.4".tool_search]
        mode = "auto"
        "#,
    )
    .unwrap();

    let tool_search = config.tool_search.unwrap();
    assert_eq!(tool_search.mode.as_deref(), Some("provider_native"));
    assert_eq!(tool_search.max_catalog_items, Some(200));
    assert_eq!(tool_search.include_mcp, Some(true));
    assert_eq!(tool_search.include_skills, Some(false));
    assert_eq!(tool_search.provider_variant.as_deref(), Some("bm25"));
    assert_eq!(
        config
            .providers
            .get("openai")
            .and_then(|provider| provider.tool_search.as_ref())
            .and_then(|tool_search| tool_search.mode.as_deref()),
        Some("provider_native")
    );
    assert_eq!(
        config
            .models
            .get(&roder_api::ModelRef::roder("openai", "gpt-5.4"))
            .and_then(|model| model.tool_search.as_ref())
            .and_then(|tool_search| tool_search.mode.as_deref()),
        Some("auto")
    );
}

#[test]
fn deserializes_custom_model_edit_tool_config() {
    let config: Config = toml::from_str(
        r#"
        [models."roder/openai/custom-openai"]
        edit_tool = "patch"
        parallel_tool_calls = false

        [models."roder/anthropic/custom-claude"]
        edit_tool = "edit"
        parallel_tool_calls = true
        "#,
    )
    .unwrap();

    let custom_openai = roder_api::ModelRef::roder("openai", "custom-openai");
    let custom_claude = roder_api::ModelRef::roder("anthropic", "custom-claude");
    assert_eq!(
        config
            .models
            .get(&custom_openai)
            .and_then(|model| model.edit_tool.as_deref()),
        Some("patch")
    );
    assert_eq!(
        config
            .models
            .get(&custom_openai)
            .and_then(|model| model.parallel_tool_calls),
        Some(false)
    );
    assert_eq!(
        config
            .models
            .get(&custom_claude)
            .and_then(|model| model.edit_tool.as_deref()),
        Some("edit")
    );
    assert_eq!(
        config
            .models
            .get(&custom_claude)
            .and_then(|model| model.parallel_tool_calls),
        Some(true)
    );
}

#[test]
fn deserializes_browser_use_config() {
    let config: Config = toml::from_str(
        r#"
        [browser_use]
        enabled = true
        headless = true
        uvx = "/opt/homebrew/bin/uvx"
        "#,
    )
    .unwrap();
    let browser_use = config.browser_use.unwrap();
    assert!(browser_use.enabled);
    assert!(browser_use.headless);
    assert_eq!(browser_use.package, None);
    assert_eq!(
        browser_use.uvx.as_deref(),
        Some(std::path::Path::new("/opt/homebrew/bin/uvx"))
    );
    let minimal: Config = toml::from_str("[browser_use]\nenabled = true\n").unwrap();
    assert!(!minimal.browser_use.unwrap().headless);
}

#[test]
fn deserializes_zerolang_config() {
    let config: Config = toml::from_str(
        r#"
        [zerolang]
        binary = "/opt/zero/bin/zero"
        timeout_seconds = 45
        artifact_dir = ".zero/roder"
        "#,
    )
    .unwrap();

    let zerolang = config.zerolang.unwrap();
    assert_eq!(
        zerolang.binary.as_deref(),
        Some(Path::new("/opt/zero/bin/zero"))
    );
    assert_eq!(zerolang.timeout_seconds, Some(45));
    assert_eq!(
        zerolang.artifact_dir.as_deref(),
        Some(Path::new(".zero/roder"))
    );
}
