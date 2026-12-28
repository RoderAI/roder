use roder_api::skills::SkillExposure;
use std::fs;
use std::path::PathBuf;

use crate::loader::load_config_file_from_path;
use crate::overlay::apply_env_overrides_with;
use crate::*;

use super::{temp_config_dir, write_skill};

#[test]
fn media_image_generation_config_deserializes_from_toml() {
    let config: Config = toml::from_str(
        r#"
        [media]
        artifacts_dir = "/tmp/artifacts"

        [media.image_generation]
        default_provider = "openai"
        default_model = "gpt-image-2"
        max_outputs = 4
        max_input_images = 16

        [media.image_generation.providers.openai]
        enabled = true
        api_key_env = "OPENAI_API_KEY"
        base_url = "https://api.openai.com/v1"

        [media.image_generation.providers.google]
        enabled = true
        api_key_env = "GEMINI_API_KEY"
        default_model = "gemini-3.1-flash-image"
        "#,
    )
    .unwrap();

    let media = config.media.clone().unwrap();
    let image_generation = media.image_generation.unwrap();
    assert_eq!(image_generation.default_provider.as_deref(), Some("openai"));
    assert_eq!(
        image_generation.default_model.as_deref(),
        Some("gpt-image-2")
    );
    assert_eq!(image_generation.max_outputs, Some(4));
    assert_eq!(image_generation.max_input_images, Some(16));
    let google = image_generation.providers.get("google").unwrap();
    assert_eq!(google.enabled, Some(true));
    assert_eq!(google.api_key_env.as_deref(), Some("GEMINI_API_KEY"));
    assert_eq!(
        google.default_model.as_deref(),
        Some("gemini-3.1-flash-image")
    );
    validate_media_config(&config).unwrap();
}

#[test]
fn media_image_generation_config_validation_rejects_bad_limits_and_models() {
    let config: Config = toml::from_str(
        r#"
        [media.image_generation]
        max_outputs = 0
        "#,
    )
    .unwrap();
    let error = validate_media_config(&config).unwrap_err();
    assert!(error.to_string().contains("max_outputs"));

    let config: Config = toml::from_str(
        r#"
        [media.image_generation]
        default_provider = "google"
        default_model = "gpt-image-2"
        "#,
    )
    .unwrap();
    let error = validate_media_config(&config).unwrap_err();
    assert!(error.to_string().contains("not a known google image model"));

    let config: Config = toml::from_str(
        r#"
        [media.image_generation.providers.openai]
        default_model = "dall-e-1"
        "#,
    )
    .unwrap();
    let error = validate_media_config(&config).unwrap_err();
    assert!(error.to_string().contains("known models: gpt-image-2"));

    // Unknown custom providers may declare models Roder does not know.
    let config: Config = toml::from_str(
        r#"
        [media.image_generation.providers.custom]
        default_model = "my-image-model"
        "#,
    )
    .unwrap();
    validate_media_config(&config).unwrap();
}

#[test]
fn knowledge_config_deserializes_with_defaults() {
    let config: Config = toml::from_str(
        r#"
        [knowledge]
        "#,
    )
    .unwrap();
    let knowledge = config.knowledge.unwrap();
    assert!(knowledge.enabled);
    assert!(knowledge.recall);
    assert_eq!(knowledge.recall_limit, None);
    assert_eq!(knowledge.backend, None);
    assert_eq!(knowledge.store_path, None);

    let config: Config = toml::from_str(
        r#"
        [knowledge]
        enabled = false
        recall = false
        recall_limit = 7
        backend = "markdown"
        store_path = "/tmp/knowledge"
        "#,
    )
    .unwrap();
    let knowledge = config.knowledge.unwrap();
    assert!(!knowledge.enabled);
    assert!(!knowledge.recall);
    assert_eq!(knowledge.recall_limit, Some(7));
    assert_eq!(knowledge.backend.as_deref(), Some("markdown"));
    assert_eq!(knowledge.store_path, Some(PathBuf::from("/tmp/knowledge")));
}

#[test]
fn forks_config_resolves_default_provider_deterministically() {
    let config: Config = toml::from_str(
        r#"
        [forks]
        default_provider = "rift"
        base_dir = "/tmp/forks"
        "#,
    )
    .unwrap();
    assert_eq!(default_fork_provider(&config), "rift");
    assert_eq!(
        config.forks.as_ref().unwrap().base_dir.as_deref(),
        Some("/tmp/forks")
    );

    let empty: Config = toml::from_str("").unwrap();
    assert_eq!(default_fork_provider(&empty), "git-worktree");
}

#[test]
fn review_config_round_trips_through_toml() {
    let config: Config = toml::from_str(
        r#"
        [review]
        default_publisher = "github"
        model = "opus"

        [review.publishers.github]
        mode = "auto"
        event = "COMMENT"

        [review.publishers.vex]
        endpoint = "https://vex.example"
        "#,
    )
    .unwrap();

    let review = config.review.clone().expect("[review] block");
    assert_eq!(review.default_publisher.as_deref(), Some("github"));
    assert_eq!(review.model.as_deref(), Some("opus"));

    // Publisher blocks stay opaque here: their shape belongs to the
    // publisher's own crate, so a new publisher never edits this struct.
    let github = review
        .publisher("github")
        .expect("[review.publishers.github]");
    assert_eq!(
        github.get("mode").and_then(toml::Value::as_str),
        Some("auto")
    );
    assert_eq!(
        github.get("event").and_then(toml::Value::as_str),
        Some("COMMENT")
    );
    let vex = review.publisher("vex").expect("[review.publishers.vex]");
    assert_eq!(
        vex.get("endpoint").and_then(toml::Value::as_str),
        Some("https://vex.example")
    );
    assert!(review.publisher("nope").is_none());

    let encoded = toml::to_string_pretty(&config).unwrap();
    let decoded: Config = toml::from_str(&encoded).unwrap();
    assert_eq!(decoded.review, config.review);

    // An absent block must stay absent rather than materializing defaults.
    let empty: Config = toml::from_str("").unwrap();
    assert!(empty.review.is_none());
}

#[test]
fn sessions_env_overrides_select_postgres() {
    let mut config = Config::default();
    apply_env_overrides_with(&mut config, |key| match key {
        "RODER_SESSION_STORE" => Some("postgres".to_string()),
        "RODER_POSTGRES_SESSION_URL" => Some("postgres://user:secret@localhost/db".to_string()),
        "RODER_POSTGRES_SESSION_TENANT" => Some("tenant-a".to_string()),
        "RODER_POSTGRES_SESSION_MAX_CONNECTIONS" => Some("7".to_string()),
        _ => None,
    });

    let sessions = config.sessions.unwrap();
    assert_eq!(sessions.store, "postgres");
    let postgres = sessions.postgres.unwrap();
    assert_eq!(
        postgres.database_url.as_deref(),
        Some("postgres://user:secret@localhost/db")
    );
    assert_eq!(postgres.tenant_id.as_deref(), Some("tenant-a"));
    assert_eq!(postgres.max_connections, Some(7));
}

#[test]
fn skills_registry_loads_local_agent_claude_and_cursor_roots_from_project_root() {
    let project = temp_config_dir("local-skills-roots");
    std::fs::create_dir_all(project.join(".git")).unwrap();
    let workspace = project.join("nested/workspace");
    std::fs::create_dir_all(&workspace).unwrap();

    write_skill(
        &project.join(".agents/skills/agent-local"),
        "agent-local",
        "Agent local skill",
    );
    write_skill(
        &project.join(".claude/skills/claude-local"),
        "claude-local",
        "Claude local skill",
    );
    write_skill(
        &project.join(".cursor/skills/cursor-local"),
        "cursor-local",
        "Cursor local skill",
    );
    std::fs::create_dir_all(project.join(".cursor/rules")).unwrap();
    std::fs::write(
        project.join(".cursor/rules/Review Rule.mdc"),
        "---\ndescription: Cursor rule skill\nalwaysApply: true\n---\n# Review rule\nApply this rule.\n",
    )
    .unwrap();

    let registry = build_skills_registry(&workspace, None);
    let skill_names = registry
        .skills()
        .iter()
        .map(|skill| skill.descriptor.name.as_str())
        .collect::<Vec<_>>();

    assert!(skill_names.contains(&"agent-local"));
    assert!(skill_names.contains(&"claude-local"));
    assert!(skill_names.contains(&"cursor-local"));
    assert!(skill_names.contains(&"review-rule"));

    let cursor_rule = registry
        .skills()
        .iter()
        .find(|skill| skill.descriptor.name == "review-rule")
        .expect("cursor rule skill");
    assert_eq!(cursor_rule.descriptor.exposure, SkillExposure::Global);
    assert!(
        cursor_rule
            .descriptor
            .canonical_path
            .ends_with(".cursor/rules/Review Rule.mdc")
    );
}

#[test]
fn memories_honcho_backend_deserializes_and_env_override_applies() {
    let mut config: Config = toml::from_str(
        r#"
        [memories]
        backend = "sqlite"

        [memories.honcho]
        base_url = "https://honcho.internal"
        workspace_id = "agents"
        peer_id = "memory-writer"
        session_id = "pinned-session"
        api_key_env = "MY_HONCHO_KEY"
        "#,
    )
    .unwrap();
    apply_env_overrides_with(&mut config, |key| match key {
        "RODER_MEMORY_BACKEND" => Some("honcho".to_string()),
        _ => None,
    });
    let memories = config.memories.unwrap();
    assert_eq!(memories.backend.as_deref(), Some("honcho"));
    let honcho = memories.honcho.unwrap();
    assert_eq!(
        honcho,
        HonchoMemoriesConfig {
            base_url: Some("https://honcho.internal".to_string()),
            workspace_id: Some("agents".to_string()),
            peer_id: Some("memory-writer".to_string()),
            session_id: Some("pinned-session".to_string()),
            api_key_env: Some("MY_HONCHO_KEY".to_string()),
        }
    );
}

#[test]
fn memories_embeddings_config_deserializes_and_env_overrides_apply() {
    let mut config: Config = toml::from_str(
        r#"
        [memories]
        store_path = "/tmp/roder-mem.sqlite3"
        embedding_provider = "openai"
        embedding_model = "text-embedding-3-large"
        include_global_with_project = true

        [embedding_providers.local]
        enabled = true
        command = ["embedder", "--json"]
        dimensions = 384

        [embedding_providers.google]
        enabled = true
        api_key_env = "GEMINI_API_KEY"
        endpoint = "https://generativelanguage.googleapis.com/v1beta"
        model = "gemini-embedding-2"
        dimensions = 3072

        [embedding_providers.zeroentropy]
        enabled = true
        api_key_env = "ZEROENTROPY_API_KEY"
        endpoint = "https://api.zeroentropy.dev/v1"
        model = "zembed-1"
        dimensions = 2560
        encoding_format = "base64"
        latency = "fast"
        "#,
    )
    .unwrap();
    apply_env_overrides_with(&mut config, |key| match key {
        "RODER_MEMORY_EMBEDDING_PROVIDER" => Some("local".to_string()),
        "RODER_MEMORY_EMBEDDING_MODEL" => Some("mini".to_string()),
        _ => None,
    });
    let memories = config.memories.unwrap();
    assert_eq!(memories.embedding_provider.as_deref(), Some("local"));
    assert_eq!(memories.embedding_model.as_deref(), Some("mini"));
    assert_eq!(
        config.embedding_providers["local"]
            .command
            .as_ref()
            .unwrap()[0],
        "embedder"
    );
    let google = &config.embedding_providers["google"];
    assert_eq!(google.api_key_env.as_deref(), Some("GEMINI_API_KEY"));
    assert_eq!(
        google.endpoint.as_deref(),
        Some("https://generativelanguage.googleapis.com/v1beta")
    );
    assert_eq!(google.model.as_deref(), Some("gemini-embedding-2"));
    assert_eq!(google.dimensions, Some(3072));
    let zeroentropy = &config.embedding_providers["zeroentropy"];
    assert_eq!(
        zeroentropy.api_key_env.as_deref(),
        Some("ZEROENTROPY_API_KEY")
    );
    assert_eq!(
        zeroentropy.endpoint.as_deref(),
        Some("https://api.zeroentropy.dev/v1")
    );
    assert_eq!(zeroentropy.model.as_deref(), Some("zembed-1"));
    assert_eq!(zeroentropy.dimensions, Some(2560));
    assert_eq!(zeroentropy.encoding_format.as_deref(), Some("base64"));
    assert_eq!(zeroentropy.latency.as_deref(), Some("fast"));
}

#[test]
fn context_config_deserializes_saves_and_env_overrides_apply() {
    let mut config: Config = toml::from_str(
        r#"
        [context]
        file_backed_dynamic_context = false
        "#,
    )
    .unwrap();
    assert!(!config.context.as_ref().unwrap().file_backed_dynamic_context);

    apply_env_overrides_with(&mut config, |key| match key {
        "RODER_FILE_BACKED_DYNAMIC_CONTEXT" => Some("true".to_string()),
        _ => None,
    });
    assert!(config.context.as_ref().unwrap().file_backed_dynamic_context);

    apply_env_overrides_with(&mut config, |key| match key {
        "RODER_DISABLE_CONTEXT_ARTIFACTS" => Some("1".to_string()),
        _ => None,
    });
    assert!(!config.context.as_ref().unwrap().file_backed_dynamic_context);

    let path =
        std::env::temp_dir().join(format!("roder-config-context-{}.toml", std::process::id()));
    let _ = fs::remove_file(&path);
    save_file_backed_dynamic_context_to_path(&path, false).unwrap();
    let saved = load_config_file_from_path(&path).unwrap();
    assert!(!saved.context.unwrap().file_backed_dynamic_context);
    let _ = fs::remove_file(path);
}

#[test]
fn saving_an_image_model_keeps_other_media_settings() {
    let path = temp_config_dir("image-model").join("config.toml");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        "[media.image_generation]\ndefault_provider = \"openai\"\nmax_outputs = 2\n",
    )
    .unwrap();
    save_default_image_model_to_path(&path, "google", "gemini-nano-banana-3").unwrap();

    let config = load_config_file_from_path(&path).unwrap();
    validate_media_config(&config).unwrap();
    let images = config.media.unwrap().image_generation.unwrap();
    assert_eq!(images.default_provider.as_deref(), Some("google"));
    assert_eq!(
        images.default_model.as_deref(),
        Some("gemini-nano-banana-3")
    );
    assert_eq!(images.max_outputs, Some(2));
}
