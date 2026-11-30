use std::path::{Path, PathBuf};
#[cfg(feature = "memory")]
use std::sync::Arc;

#[cfg(feature = "memory")]
use roder_api::embeddings::EmbeddingProvider;
use roder_api::extension::ExtensionRegistryBuilder;
#[cfg(feature = "honcho")]
use roder_ext_honcho::{HonchoMemoryConfig, HonchoMemoryExtension};
use roder_ext_jsonl_thread_store::JsonlThreadStoreExtension;
#[cfg(feature = "knowledge")]
use roder_ext_knowledge_md::KnowledgeMdExtension;
#[cfg(feature = "memory")]
use roder_ext_memory::MemoryExtension;
#[cfg(feature = "mysql-session")]
use roder_ext_mysql_session::MysqlSessionExtension;
#[cfg(feature = "postgres-session")]
use roder_ext_postgres_session::{PostgresSessionExtension, redact_database_url};

use crate::config::SessionStoreConfig;
#[cfg(feature = "honcho")]
use crate::config::env_nonempty;

pub(crate) fn roder_home_dir() -> anyhow::Result<PathBuf> {
    let path = roder_config::config_dir();
    if path.as_os_str().is_empty() {
        anyhow::bail!("configured Roder directory cannot be empty");
    }
    Ok(path)
}

pub(crate) fn install_session_store(
    builder: &mut ExtensionRegistryBuilder,
    session_store: SessionStoreConfig,
    thread_dir: Option<PathBuf>,
    roder_home: &Path,
) -> anyhow::Result<()> {
    match session_store {
        SessionStoreConfig::Jsonl => {
            let thread_dir = thread_dir.unwrap_or_else(|| roder_home.join("threads"));
            builder.install(JsonlThreadStoreExtension::new(thread_dir))?;
        }
        #[cfg(feature = "postgres-session")]
        SessionStoreConfig::Postgres(postgres) => {
            postgres.validate().map_err(|err| {
                anyhow::anyhow!(
                    "invalid PostgreSQL session store config for {}: {err}",
                    redact_database_url(&postgres.database_url)
                )
            })?;
            builder.install(PostgresSessionExtension::new(postgres))?;
        }
        #[cfg(feature = "mysql-session")]
        SessionStoreConfig::Mysql(mysql) => {
            mysql.validate().map_err(|err| {
                anyhow::anyhow!(
                    "invalid MySQL session store config for {}: {err}",
                    roder_ext_mysql_session::redact_database_url(&mysql.database_url)
                )
            })?;
            builder.install(MysqlSessionExtension::new(mysql))?;
        }
        #[cfg(feature = "mysql-session")]
        SessionStoreConfig::MysqlOwned { config, owner } => {
            let store = roder_ext_mysql_session::MysqlSessionStore::connect_blocking(&config)?;
            builder.install(MysqlSessionExtension::from_store(
                store.with_runtime_owner(&owner)?,
            ))?;
        }
    }
    Ok(())
}

pub(crate) fn install_memory_and_knowledge(
    builder: &mut ExtensionRegistryBuilder,
    memory_enabled: bool,
    knowledge_enabled: bool,
    host_data_dir: bool,
    roder_home: &Path,
    #[cfg(feature = "memory")] memory_embedding_provider: Option<Arc<dyn EmbeddingProvider>>,
) -> anyhow::Result<()> {
    #[cfg(not(feature = "knowledge"))]
    let _ = (knowledge_enabled, host_data_dir);
    #[cfg(not(any(feature = "memory", feature = "knowledge")))]
    let _ = (builder, roder_home);
    // Without the memory feature Roder runs without memory, including when the
    // config names the default sqlite backend. Any other backend (honcho) is
    // an explicit request this build cannot meet, so it fails loudly.
    #[cfg(not(feature = "memory"))]
    if memory_enabled
        && let Some(backend) = selected_memory_backend().filter(|backend| backend != "sqlite")
    {
        anyhow::bail!("memory backend {backend:?} is not built into this Roder distribution");
    }
    #[cfg(feature = "memory")]
    match selected_memory_backend().as_deref() {
        _ if !memory_enabled => {}
        #[cfg(feature = "honcho")]
        Some("honcho") => builder.install(honcho_memory_extension()?)?,
        #[cfg(not(feature = "honcho"))]
        Some("honcho") => {
            anyhow::bail!("memory backend \"honcho\" is not built into this Roder distribution")
        }
        None | Some("sqlite") => builder.install(
            MemoryExtension::new(roder_home.join("memory"))
                .with_embedding_provider(memory_embedding_provider),
        )?,
        Some(other) => {
            anyhow::bail!("unknown memory backend {other:?}; expected \"sqlite\" or \"honcho\"")
        }
    }
    #[cfg(feature = "knowledge")]
    if knowledge_enabled {
        let knowledge = roder_config::load_config()
            .ok()
            .and_then(|config| config.knowledge)
            .unwrap_or_default();
        if knowledge.enabled {
            match knowledge.backend.as_deref() {
                None | Some("markdown") => {
                    // A host's own data folder wins over the user's store.
                    let base_path = knowledge
                        .store_path
                        .clone()
                        .filter(|_| !host_data_dir)
                        .unwrap_or_else(|| roder_home.join("knowledge"));
                    builder.install(
                        KnowledgeMdExtension::new(base_path)
                            .with_recall(knowledge.recall, knowledge.recall_limit.unwrap_or(4)),
                    )?;
                }
                Some(other) => {
                    anyhow::bail!("unknown knowledge backend {other:?}; expected \"markdown\"")
                }
            }
        }
    }
    Ok(())
}

/// `RODER_MEMORY_BACKEND` overrides `[memories] backend` via the config
/// loader's env overrides.
fn selected_memory_backend() -> Option<String> {
    roder_config::load_config()
        .ok()
        .and_then(|config| config.memories)
        .and_then(|memories| memories.backend)
        .map(|backend| backend.trim().to_ascii_lowercase())
        .filter(|backend| !backend.is_empty())
}

#[cfg(feature = "honcho")]
/// Env wins over the `[memories.honcho]` table for every connection and
/// identity field, mirroring `RODER_MEMORY_BACKEND`'s env-overrides-config
/// precedence. Hosts inject per-process tenancy (workspace/peer/session)
/// through the spawn environment; a static config entry must not silently
/// collapse those processes onto one identity.
fn honcho_memory_extension() -> anyhow::Result<HonchoMemoryExtension> {
    let honcho = roder_config::load_config()
        .ok()
        .and_then(|config| config.memories)
        .and_then(|memories| memories.honcho)
        .unwrap_or_default();
    let api_key_env = honcho
        .api_key_env
        .unwrap_or_else(|| roder_ext_honcho::API_KEY_ENV.to_string());
    let api_key = env_nonempty(&api_key_env)
        .ok_or_else(|| anyhow::anyhow!("memory backend honcho requires {api_key_env}"))?;
    let workspace_id = env_nonempty(roder_ext_honcho::WORKSPACE_ID_ENV)
        .or(honcho.workspace_id)
        .ok_or_else(|| {
            anyhow::anyhow!(
                "memory backend honcho requires a workspace id ({} or [memories.honcho] workspace_id)",
                roder_ext_honcho::WORKSPACE_ID_ENV
            )
        })?;
    Ok(HonchoMemoryExtension::new(HonchoMemoryConfig {
        api_key,
        base_url: env_nonempty(roder_ext_honcho::BASE_URL_ENV)
            .or(honcho.base_url)
            .unwrap_or_else(|| roder_ext_honcho::DEFAULT_BASE_URL.to_string()),
        workspace_id,
        peer_id: env_nonempty(roder_ext_honcho::PEER_ID_ENV)
            .or(honcho.peer_id)
            .unwrap_or_else(|| roder_ext_honcho::DEFAULT_PEER_ID.to_string()),
        session_id: env_nonempty(roder_ext_honcho::SESSION_ID_ENV).or(honcho.session_id),
    }))
}
