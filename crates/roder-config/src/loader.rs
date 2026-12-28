use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::overlay::apply_env_overrides;
use crate::validation::validate_media_config;
use crate::{Config, dynamic_workflows, marketplaces, packages};

pub const RODER_CONFIG_DIR_ENV: &str = "RODER_CONFIG_DIR";
pub const RODER_DATA_DIR_ENV: &str = "RODER_DATA_DIR";

pub fn load_config() -> anyhow::Result<Config> {
    let mut config = load_config_file()?;
    apply_env_overrides(&mut config);
    dynamic_workflows::validate_config(&config)?;
    validate_media_config(&config)?;
    Ok(config)
}

pub fn config_dir() -> PathBuf {
    std::env::var_os(RODER_CONFIG_DIR_ENV)
        .or_else(|| std::env::var_os(RODER_DATA_DIR_ENV))
        .map(PathBuf::from)
        .unwrap_or_else(default_config_dir)
}

pub fn config_file_path() -> PathBuf {
    config_path()
}

pub fn save_default_model_ref(model_ref: &roder_api::ModelRef) -> anyhow::Result<()> {
    save_default_model_ref_to_path(config_path(), model_ref)
}

pub fn save_default_model_ref_reasoning(
    model_ref: &roder_api::ModelRef,
    reasoning: Option<&str>,
) -> anyhow::Result<()> {
    save_default_model_ref_reasoning_to_path(config_path(), model_ref, reasoning)
}

pub fn save_default_provider_model(provider: &str, model: &str) -> anyhow::Result<()> {
    save_default_provider_model_to_path(config_path(), provider, model)
}

pub fn save_default_provider_model_reasoning(
    provider: &str,
    model: &str,
    reasoning: Option<&str>,
) -> anyhow::Result<()> {
    save_default_provider_model_reasoning_to_path(config_path(), provider, model, reasoning)
}

pub fn save_search_index_enabled(enabled: bool) -> anyhow::Result<()> {
    save_search_index_enabled_to_path(config_path(), enabled)
}

pub fn save_tools_shell(shell: &str) -> anyhow::Result<()> {
    save_tools_shell_to_path(config_path(), shell)
}

pub fn save_file_backed_dynamic_context(enabled: bool) -> anyhow::Result<()> {
    save_file_backed_dynamic_context_to_path(config_path(), enabled)
}

pub fn save_default_policy_mode(mode: &str) -> anyhow::Result<()> {
    save_default_policy_mode_to_path(config_path(), mode)
}

pub fn save_memory_embedding_provider(provider: &str, model: &str) -> anyhow::Result<()> {
    save_memory_embedding_provider_to_path(config_path(), provider, model)
}

pub fn save_provider_api_key(provider: &str, api_key: &str) -> anyhow::Result<()> {
    save_provider_api_key_to_path(config_path(), provider, api_key)
}

pub fn delete_provider_api_key(provider: &str) -> anyhow::Result<()> {
    delete_provider_api_key_to_path(config_path(), provider)
}

/// API key persisted for a provider in user config: the stored `api_key`,
/// falling back to the `api_key_env` indirection. Inference engines resolve
/// this per call (after their construction-time key and canonical env var) so
/// keys persisted by `providers/configure` take effect without a process
/// restart.
pub fn provider_api_key(provider: &str) -> Option<String> {
    let config = load_config().ok()?;
    let entry = config.providers.get(provider)?;
    let stored = entry
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    stored.or_else(|| {
        let value = std::env::var(entry.api_key_env.as_deref()?).ok()?;
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_string())
    })
}

/// Saves the image model used when a request names none.
pub fn save_default_image_model(provider: &str, model: &str) -> anyhow::Result<()> {
    save_default_image_model_to_path(config_path(), provider, model)
}

pub fn save_default_image_model_to_path(
    path: impl AsRef<Path>,
    provider: &str,
    model: &str,
) -> anyhow::Result<()> {
    update_config_file(path, |config| {
        let images = config
            .media
            .get_or_insert_with(Default::default)
            .image_generation
            .get_or_insert_with(Default::default);
        images.default_provider = Some(provider.to_string());
        images.default_model = Some(model.to_string());
    })
}

pub fn save_skills_config(skills: &roder_skills::SkillsConfig) -> anyhow::Result<()> {
    save_skills_config_to_path(config_path(), skills)
}

pub fn save_default_model_ref_to_path(
    path: impl AsRef<Path>,
    model_ref: &roder_api::ModelRef,
) -> anyhow::Result<()> {
    save_default_model_ref_reasoning_to_path(path, model_ref, None)
}

pub fn save_default_model_ref_reasoning_to_path(
    path: impl AsRef<Path>,
    model_ref: &roder_api::ModelRef,
    reasoning: Option<&str>,
) -> anyhow::Result<()> {
    update_config_file(path, |config| {
        config.backend = Some(model_ref.backend.clone());
        config.provider = Some(model_ref.provider.clone());
        config.model = Some(model_ref.to_string());
        if let Some(reasoning) = reasoning {
            config.reasoning = Some(reasoning.to_string());
        }
    })
}

pub fn save_default_provider_model_to_path(
    path: impl AsRef<Path>,
    provider: &str,
    model: &str,
) -> anyhow::Result<()> {
    save_default_provider_model_reasoning_to_path(path, provider, model, None)
}

pub fn save_default_provider_model_reasoning_to_path(
    path: impl AsRef<Path>,
    provider: &str,
    model: &str,
    reasoning: Option<&str>,
) -> anyhow::Result<()> {
    let model_ref = roder_api::ModelRef::roder(provider, model);
    save_default_model_ref_reasoning_to_path(path, &model_ref, reasoning)
}

pub fn save_search_index_enabled_to_path(
    path: impl AsRef<Path>,
    enabled: bool,
) -> anyhow::Result<()> {
    update_config_file(path, |config| {
        config
            .search_index
            .get_or_insert_with(Default::default)
            .enabled = enabled;
    })
}

pub fn save_tools_shell_to_path(path: impl AsRef<Path>, shell: &str) -> anyhow::Result<()> {
    let shell = shell.trim();
    if shell.is_empty() {
        anyhow::bail!("tools.shell cannot be empty");
    }
    update_config_file(path, |config| {
        config.tools.get_or_insert_with(Default::default).shell = Some(shell.to_string());
    })
}

pub fn save_file_backed_dynamic_context_to_path(
    path: impl AsRef<Path>,
    enabled: bool,
) -> anyhow::Result<()> {
    update_config_file(path, |config| {
        config
            .context
            .get_or_insert_with(Default::default)
            .file_backed_dynamic_context = enabled;
    })
}

pub fn save_default_policy_mode_to_path(path: impl AsRef<Path>, mode: &str) -> anyhow::Result<()> {
    update_config_file(path, |config| {
        config
            .policy_modes
            .get_or_insert_with(Default::default)
            .default = Some(mode.to_string());
    })
}

pub fn save_memory_embedding_provider_to_path(
    path: impl AsRef<Path>,
    provider: &str,
    model: &str,
) -> anyhow::Result<()> {
    update_config_file(path, |config| {
        let memories = config.memories.get_or_insert_with(Default::default);
        memories.embedding_provider = Some(provider.to_string());
        memories.embedding_model = Some(model.to_string());
    })
}

pub fn save_provider_api_key_to_path(
    path: impl AsRef<Path>,
    provider: &str,
    api_key: &str,
) -> anyhow::Result<()> {
    update_config_file(path, |config| {
        config
            .providers
            .entry(provider.to_string())
            .or_default()
            .api_key = Some(api_key.to_string());
    })
}

pub fn delete_provider_api_key_to_path(
    path: impl AsRef<Path>,
    provider: &str,
) -> anyhow::Result<()> {
    update_config_file(path, |config| {
        if let Some(p) = config.providers.get_mut(provider) {
            p.api_key = None;
        }
    })
}

pub fn save_skills_config_to_path(
    path: impl AsRef<Path>,
    skills: &roder_skills::SkillsConfig,
) -> anyhow::Result<()> {
    update_config_file(path, |config| {
        config.skills = Some(skills.clone());
    })
}

pub fn build_skills_registry(
    workspace: impl AsRef<Path>,
    skills: Option<&roder_skills::SkillsConfig>,
) -> roder_skills::SkillRegistry {
    let workspace = workspace.as_ref();
    let mut options = roder_skills::SkillRegistryOptions::new(workspace);
    options.config_rules = skills
        .map(|skills| skills.config.clone())
        .unwrap_or_default();
    for (root, canonical_prefix) in local_skill_roots(workspace) {
        options
            .roots
            .push(roder_skills::SkillRoot::workspace(root, canonical_prefix));
    }
    if let Some(home) = dirs::home_dir() {
        options.roots.push(roder_skills::SkillRoot::user(
            home.join(".codex/skills"),
            "user://.codex/skills",
        ));
    }
    if let Ok(store) = marketplaces::load_marketplace_store() {
        for plugin in store.installed_plugins.iter().filter(|plugin| {
            plugin.state == roder_api::marketplace::MarketplaceInstallState::Installed
        }) {
            options.roots.push(roder_skills::SkillRoot::plugin(
                plugin.variant_key.clone(),
                PathBuf::from(&plugin.install_path).join("skills"),
                format!("plugin://{}/skills", plugin.variant_key),
            ));
        }
    }
    let package_paths = packages::PackagePaths::standard(Some(workspace));
    for (package_id, root, canonical_prefix) in packages::package_skill_roots(&package_paths) {
        options.roots.push(roder_skills::SkillRoot::plugin(
            format!("pkg-{package_id}"),
            root,
            canonical_prefix,
        ));
    }
    roder_skills::SkillRegistry::load(options)
}

fn local_skill_roots(workspace: &Path) -> Vec<(PathBuf, String)> {
    let workspace = absolute_path(workspace);
    let project_root = project_root_for_skill_scan(&workspace);
    let mut bases = Vec::new();
    let mut current = workspace.as_path();
    loop {
        bases.push(current.to_path_buf());
        if current == project_root {
            break;
        }
        let Some(parent) = current.parent() else {
            break;
        };
        current = parent;
    }
    bases.reverse();

    let mut roots = Vec::new();
    let mut seen = HashSet::new();
    for base in bases {
        for relative in [
            ".agents/skills",
            ".claude/skills",
            ".cursor/skills",
            ".cursor/rules",
        ] {
            let root = base.join(relative);
            if !root.exists() && base != workspace {
                continue;
            }
            let key = root.clone();
            if !seen.insert(key) {
                continue;
            }
            let canonical_prefix =
                format!("workspace://{}", relative_path_string(&project_root, &root));
            roots.push((root, canonical_prefix));
        }
    }
    roots
}

fn project_root_for_skill_scan(workspace: &Path) -> PathBuf {
    let mut cargo_root = None;
    for ancestor in workspace.ancestors() {
        if ancestor.join(".git").exists() {
            return ancestor.to_path_buf();
        }
        if ancestor.join("Cargo.toml").exists() {
            cargo_root = Some(ancestor.to_path_buf());
        }
    }
    cargo_root.unwrap_or_else(|| workspace.to_path_buf())
}

fn absolute_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    }
}

fn relative_path_string(from: &Path, to: &Path) -> String {
    if let Ok(relative) = to.strip_prefix(from) {
        return path_to_slash_string(relative);
    }

    let from_components: Vec<_> = from.components().collect();
    let to_components: Vec<_> = to.components().collect();
    let common = from_components
        .iter()
        .zip(to_components.iter())
        .take_while(|(left, right)| left == right)
        .count();
    if common == 0 {
        return path_to_slash_string(to);
    }

    let mut relative = PathBuf::new();
    for _ in common..from_components.len() {
        relative.push("..");
    }
    for component in &to_components[common..] {
        relative.push(component.as_os_str());
    }
    path_to_slash_string(&relative)
}

fn path_to_slash_string(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if text.is_empty() {
        ".".to_string()
    } else {
        text
    }
}

pub(crate) fn update_config_file(
    path: impl AsRef<Path>,
    mutate: impl FnOnce(&mut Config),
) -> anyhow::Result<()> {
    let path = path.as_ref();
    let mut config = load_config_file_from_path(path)?;
    mutate(&mut config);
    save_config_file_to_path(path, &config)
}

fn load_config_file() -> anyhow::Result<Config> {
    load_config_file_from_path(config_path())
}

pub(crate) fn load_config_file_from_path(path: impl AsRef<Path>) -> anyhow::Result<Config> {
    let path = path.as_ref();
    if !path.exists() {
        return Ok(Config::default());
    }
    let content = fs::read_to_string(path)?;
    let config = toml::from_str(&content)?;
    Ok(config)
}

pub(crate) fn save_config_file_to_path(
    path: impl AsRef<Path>,
    config: &Config,
) -> anyhow::Result<()> {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let content = toml::to_string_pretty(config)?;
    fs::write(path, content)?;
    Ok(())
}

pub(crate) fn config_path() -> PathBuf {
    config_dir().join("config.toml")
}

fn default_config_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".roder")
}
