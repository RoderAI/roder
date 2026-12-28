use std::path::{Path, PathBuf};
use std::sync::Arc;

use roder_api::ModelRef;
use roder_api::backend::AgentBackend;
use roder_api::capabilities::CapabilityGrant;
use roder_api::extension::ExtensionRegistryBuilder;
use roder_api::inference::RuntimeProfile;
use roder_api::policy_mode::PolicyMode;
#[cfg(feature = "antigravity")]
use roder_ext_antigravity_backend::AntigravityBackendExtension;
use roder_ext_claude_code_backend::ClaudeCodeBackendExtension;
use roder_ext_codex_backend::CodexBackendExtension;
use roder_ext_pi_backend::PiBackendExtension;
use roder_protocol::JsonRpcResponse;
use roder_tui::TuiStartup;

use crate::McpStart;

pub(crate) fn decode_response<T: serde::de::DeserializeOwned>(
    res: JsonRpcResponse,
) -> anyhow::Result<T> {
    if let Some(error) = res.error {
        if let Some(data) = error.data {
            anyhow::bail!("{} ({})\n{}", error.message, error.code, data);
        }
        anyhow::bail!("{} ({})", error.message, error.code);
    }
    let Some(result) = res.result else {
        anyhow::bail!("missing result");
    };
    Ok(serde_json::from_value(result)?)
}

/// Hidden flag beside a `--model` that Roder added itself to restart on the
/// model picked in the TUI, as opposed to one the user typed.
pub(crate) const PICKED_MODEL_FLAG: &str = "--model-picked";

#[derive(Debug, Clone, Default)]
pub(crate) struct CliOptions {
    pub(crate) backend: Backend,
    pub(crate) backend_explicit: bool,
    pub(crate) model_ref: Option<ModelRef>,
    /// The user typed `--model`: the choice belongs to this run and never
    /// becomes the saved default.
    pub(crate) model_for_this_run: bool,
    /// `roder exec`: leaves user config alone, and fails rather than answer
    /// with a different model than `--model` asked for.
    pub(crate) one_shot: bool,
    pub(crate) policy_mode: Option<PolicyMode>,
    pub(crate) runtime_profile: Option<RuntimeProfile>,
    pub(crate) team_display: Option<roder_api::teams::AgentTeamDisplayMode>,
    pub(crate) startup: TuiStartup,
    pub(crate) record_api_transcript: Option<PathBuf>,
    pub(crate) record_ui_frames: bool,
    pub(crate) persistent: bool,
    /// `--browser-use`: enable the browser-use provider for this session.
    pub(crate) browser_use: bool,
    /// `--verbosity`: response detail for models that support it.
    pub(crate) verbosity: Option<String>,
    /// Set by a daemon that wakes threads on schedule: its automation store.
    pub(crate) thread_automations: Option<PathBuf>,
    pub(crate) mcp_start: McpStart,
}

impl CliOptions {
    /// Defaults for a command that runs turns.
    pub(crate) fn for_turns() -> Self {
        Self {
            mcp_start: McpStart::Wait,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Backend {
    #[default]
    Roder,
    Codex,
    Pi,
    #[cfg(feature = "antigravity")]
    Antigravity,
    ClaudeCode,
}

impl Backend {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Backend::Roder => "roder",
            Backend::Codex => "codex",
            Backend::Pi => roder_ext_pi_backend::ID,
            #[cfg(feature = "antigravity")]
            Backend::Antigravity => "antigravity",
            Backend::ClaudeCode => "claude-code",
        }
    }
}

pub(crate) fn startup_model(
    backend: Backend,
    model_ref: Option<&ModelRef>,
    default_model: String,
) -> String {
    if backend == Backend::Roder {
        model_ref
            .filter(|candidate| candidate.is_roder())
            .map(ToString::to_string)
            .unwrap_or(default_model)
    } else {
        model_ref
            .filter(|candidate| candidate.backend == backend.id())
            .map(ToString::to_string)
            .unwrap_or_default()
    }
}

pub(crate) fn require_native_backend(backend: Backend, command: &str) -> anyhow::Result<()> {
    if backend != Backend::Roder {
        let id = backend.id();
        anyhow::bail!(
            "roder {command} does not support external agent backends; use `roder --backend {id}` or `roder app-server --backend {id}`"
        );
    }
    Ok(())
}

pub(crate) fn selected_agent_backend(
    backend: Backend,
) -> anyhow::Result<Option<Arc<dyn AgentBackend>>> {
    if backend == Backend::Roder {
        return Ok(None);
    }
    let mut registry = ExtensionRegistryBuilder::new();
    let backend_id = match backend {
        Backend::Roder => unreachable!("native backend returned above"),
        Backend::Codex => {
            registry.install(CodexBackendExtension)?;
            registry.grant_capability(
                "roder-ext-codex-backend",
                CapabilityGrant::new("process.codex"),
            );
            "codex"
        }
        Backend::Pi => {
            registry.install(PiBackendExtension)?;
            registry.grant_capability(
                roder_ext_pi_backend::EXTENSION_ID,
                CapabilityGrant::new(roder_ext_pi_backend::CAPABILITY),
            );
            roder_ext_pi_backend::ID
        }
        #[cfg(feature = "antigravity")]
        Backend::Antigravity => {
            registry.install(AntigravityBackendExtension)?;
            registry.grant_capability(
                "roder-ext-antigravity-backend",
                CapabilityGrant::new("process.agy"),
            );
            "antigravity"
        }
        Backend::ClaudeCode => {
            registry.install(ClaudeCodeBackendExtension {
                state_dir: roder_config::config_dir().join("claude-code-threads"),
            })?;
            registry.grant_capability(
                roder_ext_claude_code_backend::EXTENSION_ID,
                CapabilityGrant::new("process.claude-code-terminal"),
            );
            roder_ext_claude_code_backend::ID
        }
    };
    Ok(registry.build()?.agent_backend(backend_id))
}

/// Agent backends compiled into this binary, offered by the TUI's backend menu.
pub(crate) fn built_in_agent_backends() -> Vec<roder_tui::AgentBackendChoice> {
    roder_tui::AgentBackendChoice::ALL
        .into_iter()
        .filter(|choice| {
            cfg!(feature = "antigravity") || *choice != roder_tui::AgentBackendChoice::Antigravity
        })
        .collect()
}

pub(crate) fn extract_global_config_dir(
    args: &[String],
) -> anyhow::Result<(Vec<String>, Option<PathBuf>)> {
    let mut stripped = Vec::with_capacity(args.len());
    let mut config_dir = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            // Everything after `--` is literal text for the subcommand.
            "--" => {
                stripped.extend_from_slice(&args[i..]);
                break;
            }
            "--config-dir" => {
                let Some(path) = args.get(i + 1) else {
                    anyhow::bail!("--config-dir requires a path");
                };
                config_dir = Some(PathBuf::from(path));
                i += 1;
            }
            arg if arg.starts_with("--config-dir=") => {
                config_dir = Some(PathBuf::from(&arg["--config-dir=".len()..]));
            }
            _ => stripped.push(args[i].clone()),
        }
        i += 1;
    }
    Ok((stripped, config_dir))
}

pub(crate) fn parse_backend(value: &str) -> anyhow::Result<Backend> {
    let normalized = roder_api::normalize_backend_id(value);
    match normalized.as_str() {
        "roder" => Ok(Backend::Roder),
        "codex" => Ok(Backend::Codex),
        "pi" => Ok(Backend::Pi),
        #[cfg(feature = "antigravity")]
        "antigravity" => Ok(Backend::Antigravity),
        "claude-code" => Ok(Backend::ClaudeCode),
        #[cfg(not(feature = "antigravity"))]
        "antigravity" => {
            anyhow::bail!("the antigravity backend is not built into this Roder distribution")
        }
        #[cfg(feature = "antigravity")]
        _ => anyhow::bail!(
            "unknown backend {value:?}; expected roder, codex, antigravity, claude-code, or pi"
        ),
        #[cfg(not(feature = "antigravity"))]
        _ => anyhow::bail!("unknown backend {value:?}; expected roder, codex, claude-code, or pi"),
    }
}

pub(crate) fn parse_model_ref_arg(value: &str) -> anyhow::Result<(Backend, ModelRef)> {
    let model_ref = ModelRef::parse_or_auto(value).map_err(|_| {
        anyhow::anyhow!(
            "invalid --model {value:?}; expected 'auto' or canonical '<backend>/<provider>/<model_id>' (for example roder/anthropic/claude-sonnet-5 or codex/openai/gpt-6.3-astra)"
        )
    })?;
    let backend = parse_backend(&model_ref.backend)?;
    Ok((backend, model_ref))
}

pub(crate) fn apply_backend_and_model(
    options: &mut CliOptions,
    explicit_backend: Option<Backend>,
    raw_model: Option<&str>,
) -> anyhow::Result<()> {
    if let Some(raw) = raw_model {
        let (model_backend, model_ref) = parse_model_ref_arg(raw)?;
        if let Some(explicit) = explicit_backend
            && explicit != model_backend
        {
            anyhow::bail!(
                "--backend {} conflicts with --model {raw} (backend {})",
                explicit.id(),
                model_backend.id()
            );
        }
        options.backend = model_backend;
        options.backend_explicit = true;
        options.model_ref = Some(model_ref);
        options.model_for_this_run = true;
    } else if let Some(explicit) = explicit_backend {
        options.backend = explicit;
        options.backend_explicit = true;
    }
    Ok(())
}

/// Apply configured/environment `backend` and canonical `model` defaults when
/// CLI flags did not override them.
pub(crate) fn resolve_effective_backend_and_model(
    options: &mut CliOptions,
    cfg: &roder_config::Config,
) -> anyhow::Result<()> {
    if options.model_ref.is_some() {
        return Ok(());
    }
    let config_model_ref = cfg.default_model_ref()?;
    if !options.backend_explicit {
        if let Some(model_ref) = config_model_ref {
            options.backend = parse_backend(&model_ref.backend)?;
            options.model_ref = Some(model_ref);
            return Ok(());
        }
        if let Some(raw_backend) = cfg
            .backend
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            options.backend = parse_backend(raw_backend)?;
        }
    } else if let Some(model_ref) = config_model_ref
        && model_ref.backend == options.backend.id()
    {
        options.model_ref = Some(model_ref);
    }
    Ok(())
}

pub(crate) fn apply_config_dir_override(path: &Path) -> anyhow::Result<PathBuf> {
    let path = expand_config_dir_path(path)?;
    if path.as_os_str().is_empty() {
        anyhow::bail!("--config-dir cannot be empty");
    }
    // SAFETY: the CLI applies this process-wide override at startup, before
    // Roder creates async worker threads or reads configuration-dependent
    // state. The paired variables keep older data-dir-aware crates aligned.
    unsafe {
        std::env::set_var(roder_config::RODER_CONFIG_DIR_ENV, &path);
        std::env::set_var(roder_config::RODER_DATA_DIR_ENV, &path);
    }
    Ok(path)
}

fn expand_config_dir_path(path: &Path) -> anyhow::Result<PathBuf> {
    let text = path.to_string_lossy();
    let expanded = if text == "~" {
        cli_home_dir().ok_or_else(|| anyhow::anyhow!("could not resolve home directory"))?
    } else if let Some(rest) = text.strip_prefix("~/") {
        cli_home_dir()
            .ok_or_else(|| anyhow::anyhow!("could not resolve home directory"))?
            .join(rest)
    } else {
        path.to_path_buf()
    };
    if expanded.is_absolute() {
        Ok(expanded)
    } else {
        Ok(std::env::current_dir()?.join(expanded))
    }
}

fn cli_home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

pub(crate) fn parse_cli_options(args: &[String]) -> anyhow::Result<CliOptions> {
    let mut options = CliOptions::for_turns();
    let mut explicit_backend = None;
    let mut raw_model = None;
    let mut picked_model = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--backend" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--backend requires a backend ID"))?;
                explicit_backend = Some(parse_backend(value)?);
                i += 1;
            }
            arg if arg.starts_with("--backend=") => {
                explicit_backend = Some(parse_backend(&arg["--backend=".len()..])?);
            }
            "--model" => {
                raw_model = Some(
                    args.get(i + 1)
                        .ok_or_else(|| anyhow::anyhow!("--model requires a value"))?
                        .clone(),
                );
                i += 1;
            }
            arg if arg.starts_with("--model=") => {
                raw_model = Some(arg["--model=".len()..].to_string());
            }
            PICKED_MODEL_FLAG => picked_model = true,
            "resume" => {
                let thread_id = args.get(i + 1).filter(|value| !value.starts_with("--"));
                options.startup = match thread_id {
                    Some(thread_id) => {
                        i += 1;
                        TuiStartup::ResumeThread(thread_id.clone())
                    }
                    None => TuiStartup::ResumeMenu,
                };
            }
            "--yolo" => options.policy_mode = Some(PolicyMode::Bypass),
            "--mode" => {
                let Some(mode) = args.get(i + 1) else {
                    anyhow::bail!("--mode requires a value");
                };
                options.policy_mode = Some(parse_policy_mode(mode)?);
                i += 1;
            }
            arg if arg.starts_with("--mode=") => {
                options.policy_mode = Some(parse_policy_mode(&arg["--mode=".len()..])?);
            }
            "--profile" => {
                let Some(profile) = args.get(i + 1) else {
                    anyhow::bail!("--profile requires a value");
                };
                options.runtime_profile = Some(parse_runtime_profile(profile)?);
                i += 1;
            }
            arg if arg.starts_with("--profile=") => {
                options.runtime_profile = Some(parse_runtime_profile(&arg["--profile=".len()..])?);
            }
            "--team-display" => {
                let Some(mode) = args.get(i + 1) else {
                    anyhow::bail!("--team-display requires a value");
                };
                options.team_display = Some(parse_team_display_mode(mode)?);
                i += 1;
            }
            arg if arg.starts_with("--team-display=") => {
                options.team_display =
                    Some(parse_team_display_mode(&arg["--team-display=".len()..])?);
            }
            "--record-api-transcript" => {
                let Some(path) = args.get(i + 1) else {
                    anyhow::bail!("--record-api-transcript requires a path");
                };
                options.record_api_transcript = Some(PathBuf::from(path));
                i += 1;
            }
            arg if arg.starts_with("--record-api-transcript=") => {
                options.record_api_transcript =
                    Some(PathBuf::from(&arg["--record-api-transcript=".len()..]));
            }
            "--record-ui-frames" => options.record_ui_frames = true,
            "--persistent" => options.persistent = true,
            "--browser-use" => options.browser_use = true,
            _ => {}
        }
        i += 1;
    }
    apply_backend_and_model(&mut options, explicit_backend, raw_model.as_deref())?;
    options.model_for_this_run &= !picked_model;
    Ok(options)
}

pub(crate) fn parse_policy_mode(mode: &str) -> anyhow::Result<PolicyMode> {
    match mode.trim() {
        "default" => Ok(PolicyMode::Default),
        "accept_all" | "accept-all" | "accept_edits" | "accept-edits" => Ok(PolicyMode::AcceptAll),
        "bypass" | "yolo" => Ok(PolicyMode::Bypass),
        other => anyhow::bail!(
            "unsupported policy mode {other:?}; expected default, accept_all, or bypass"
        ),
    }
}

pub(crate) fn parse_runtime_profile(profile: &str) -> anyhow::Result<RuntimeProfile> {
    profile.parse()
}

pub(crate) fn parse_team_display_mode(
    mode: &str,
) -> anyhow::Result<roder_api::teams::AgentTeamDisplayMode> {
    match mode.trim().to_ascii_lowercase().as_str() {
        "auto" => Ok(roder_api::teams::AgentTeamDisplayMode::Auto),
        "in-process" | "in_process" | "inprocess" => {
            Ok(roder_api::teams::AgentTeamDisplayMode::InProcess)
        }
        "tmux" => Ok(roder_api::teams::AgentTeamDisplayMode::Tmux),
        "iterm2" | "iterm" => Ok(roder_api::teams::AgentTeamDisplayMode::Iterm2),
        other => anyhow::bail!(
            "unsupported team display mode {other:?}; expected auto, in-process, tmux, or iterm2"
        ),
    }
}
