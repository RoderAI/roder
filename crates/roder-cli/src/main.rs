mod acp;
mod agent_node;
#[cfg(feature = "antigravity")]
mod antigravity_auth;
#[cfg(feature = "antigravity")]
mod antigravity_setup;
mod args;
mod automations;
mod backend_relaunch;
mod bootstrap;
mod chrome;
#[cfg(test)]
mod cli_tests;
mod commands;
#[cfg(test)]
#[path = "custom_provider_tests.rs"]
mod custom_provider_tests;
mod discovery;
mod evals;
mod exec;
mod exec_events;
mod exec_output;
mod forks;
mod inference_provider_selection;
mod knowledge;
mod marketplace;
mod media;
mod packages;
mod replay;
mod resume_picker;
mod roadmap_cli;
mod runners;
mod sdk_schema;
mod skills;
mod speech;
mod stats;
mod subcommands;
#[cfg(test)]
mod tui_config;
mod version;
mod webwright;
mod workflows;
#[cfg(feature = "zerolang")]
mod zerolang;

pub(crate) use args::{
    CliOptions, apply_config_dir_override, decode_response, extract_global_config_dir,
    parse_backend, parse_cli_options, parse_policy_mode, parse_runtime_profile,
    require_native_backend,
};
pub(crate) use bootstrap::provider_keys::ProviderKeys;
#[cfg(test)]
pub(crate) use bootstrap::providers::custom_inference_providers;
pub(crate) use bootstrap::{build_runtime_from_config, build_runtime_with_config};
pub(crate) use subcommands::tasks_ps::task_get;
pub(crate) use subcommands::tui_launch::write_transcript;

/// Worker-thread stack for every Roder tokio runtime.
///
/// The agent-loop future is deep enough to blow the 2 MiB default a tokio
/// worker gets — a debug-build TUI aborts with "tokio-rt-worker has overflowed
/// its stack" on the first turn. The roadmap TUI and the app-server already
/// spawn themselves on a big stack for this reason; `main` needs the same, and
/// it must also apply to the runtime's *worker* threads, not just the thread
/// that blocks on it, because the turn runs on a worker.
pub(crate) const RODER_STACK_SIZE: usize = 32 * 1024 * 1024;

fn main() -> anyhow::Result<()> {
    if version::try_print_version()? {
        return Ok(());
    }
    // Both rustls crypto backends are compiled in (reqwest brings aws-lc-rs,
    // sqlx and the app server bring ring), so rustls cannot pick one and any
    // TLS websocket would panic. An error only means one is already set.
    let _ = rustls::crypto::ring::default_provider().install_default();
    std::thread::Builder::new()
        .name("roder-main".to_string())
        .stack_size(RODER_STACK_SIZE)
        .spawn(|| {
            tokio::runtime::Builder::new_multi_thread()
                .thread_stack_size(RODER_STACK_SIZE)
                .enable_all()
                .build()
                .expect("roder main tokio runtime")
                .block_on(run_cli())
        })?
        .join()
        .map_err(|panic| anyhow::anyhow!("Roder main thread panicked: {panic:?}"))?
}

async fn run_cli() -> anyhow::Result<()> {
    let raw_args = std::env::args().skip(1).collect::<Vec<_>>();
    let (args, config_dir) = extract_global_config_dir(&raw_args)?;
    if let Some(config_dir) = config_dir.as_deref() {
        apply_config_dir_override(config_dir)?;
    }
    match args.first().map(String::as_str) {
        Some("auth") => subcommands::auth::run_auth(&args[1..]).await,
        Some("app-server") => {
            subcommands::app_server::run_app_server_on_large_stack(args[1..].to_vec())
        }
        Some("acp") => acp::run_acp_cli(&args[1..]).await,
        Some("exec") => exec::run_exec_cli(&args[1..]).await,
        Some("commands") => {
            let cfg = roder_config::load_config()?;
            commands::run_commands_cli(&args[1..], &cfg)
        }
        Some("skills" | "skill") => skills::run_skills_cli(&args[1..]).await,
        Some("tasks") => subcommands::tasks_ps::run_tasks_cli(&args[1..]).await,
        Some("webwright") => webwright::run_webwright_cli(&args[1..]).await,
        Some("zerolang") => {
            #[cfg(feature = "zerolang")]
            return zerolang::run_zerolang_cli(&args[1..]).await;
            #[cfg(not(feature = "zerolang"))]
            anyhow::bail!("zerolang is not built into this Roder distribution")
        }
        Some("ps") => subcommands::tasks_ps::run_ps_cli(&args[1..]).await,
        Some("automation" | "automations") => automations::run_automations_cli(&args[1..]).await,
        Some("eval") => evals::run_eval_cli(&args[1..]).await,
        Some("workflow") => subcommands::workflow_team_roadmap::run_workflow_cli(&args[1..]).await,
        Some("workflows") => workflows::run_workflows_cli(&args[1..]).await,
        Some("roadmap") => {
            if subcommands::workflow_team_roadmap::roadmap_entrypoint_opens_tui(&args[1..]) {
                return subcommands::workflow_team_roadmap::run_roadmap_tui_on_large_stack(
                    args[1..].to_vec(),
                );
            }
            subcommands::workflow_team_roadmap::run_roadmap_entrypoint(&args[1..]).await
        }
        Some("marketplace" | "marketplaces") => marketplace::run_marketplace_cli(&args[1..]).await,
        Some("plugin" | "plugins") => marketplace::run_plugin_cli(&args[1..]).await,
        Some("setup") => marketplace::run_setup_cli(&args[1..]).await,
        Some("install") => packages::run_install_cli(&args[1..]),
        Some("remove") => packages::run_remove_cli(&args[1..]),
        Some("update") => packages::run_update_cli(&args[1..]),
        Some("packages" | "package") => packages::run_packages_cli(&args[1..]),
        Some("memory") => subcommands::memory::run_memory_cli(&args[1..]).await,
        Some("knowledge") => knowledge::run_knowledge_cli(&args[1..]).await,
        Some("speech") => speech::run_speech_cli(&args[1..]).await,
        Some("media") => media::run_media_cli(&args[1..]).await,
        Some("team") => subcommands::workflow_team_roadmap::run_team_cli(&args[1..]).await,
        Some("thread") => forks::run_thread_cli(&args[1..]).await,
        Some("forks") => forks::run_forks_cli(&args[1..]).await,
        Some("runners") => runners::run_runners_cli(&args[1..]).await,
        Some("stats") => stats::run_stats_cli(&args[1..]).await,
        Some("agent-node") => agent_node::run_agent_node_cli(&args[1..]).await,
        Some("chrome") => chrome::run_chrome_cli(&args[1..]).await,
        Some("replay") => replay::run_replay_cli(&args[1..]).await,
        _ => subcommands::tui_launch::run_tui_session(&args).await,
    }
}
