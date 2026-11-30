//! Cursor model listing.
//!
//! Roder ships a curated static catalog of Cursor models (known-good ids that
//! the `agent.v1.AgentService/Run` path accepts, with hand-tuned context
//! windows and reasoning options). On top of that, `list_models` refreshes the
//! set from Cursor's live model picker RPC and caches the merged result on disk
//! (same pattern as the OpenAI/OpenCode providers) so newly released
//! Cursor models appear without a Roder release.
//!
//! Endpoint (reverse-engineered from the Cursor app bundle + verified live):
//!   POST {backend}/aiserver.v1.AiService/AvailableModels
//!   content-type: application/json   body: {}   bearer: <access token>
//! Response: `{ "models": [ { serverModelName, clientDisplayName,
//!   supportsAgent, supportsImages, supportsThinking, tooltipData{ markdownContent } } ] }`.
//!
//! IMPORTANT: the picker returns effort/fast variant ids (e.g.
//! `claude-opus-4-8-high`, `composer-2.5-fast`) which DIVERGE from the bare ids
//! the Run path accepts (`claude-opus-4-8`). We therefore reduce picker ids to
//! their base form and merge them into the curated catalog rather than trusting
//! them verbatim: curated entries keep their metadata; genuinely new base ids
//! are appended with metadata derived from the picker payload.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use roder_api::catalog::{PROVIDER_CURSOR, built_in_models, models_for_provider};
use roder_api::inference::{ModelDescriptor, ReasoningEffortDescriptor};
use serde::{Deserialize, Serialize};

#[path = "models_discovery.rs"]
mod discovery;
pub use discovery::discover_models;

const DEFAULT_MODELS_CACHE_TTL: Duration = Duration::from_secs(6 * 60 * 60);

/// Base Cursor model ids that also expose a `-fast` AgentService variant.
const CURSOR_FAST_VARIANT_BASES: &[&str] = &["composer-2.5"];

/// The curated static catalog — always the authoritative base set and the
/// fallback when the live call is unavailable.
pub fn fallback_models() -> Vec<ModelDescriptor> {
    finalize_cursor_models(models_for_provider(PROVIDER_CURSOR, false))
}

/// Ensure the Cursor model list includes `-fast` variants for supported base
/// models. Idempotent: skips ids already present (catalog, cache, or prior
/// merge).
pub fn finalize_cursor_models(mut models: Vec<ModelDescriptor>) -> Vec<ModelDescriptor> {
    models.retain(|model| !is_retired_model(&model.id));
    models = enrich_models_from_catalog(models);
    append_fast_variants(&mut models);
    models
}

/// Filter provider-specific retirements even when stale caches or discovery
/// still contain them. Do not apply Cursor retirements to other providers.
fn is_retired_model(id: &str) -> bool {
    let base = base_model_id(id);
    // Grok 4.3 is rejected by AgentService. Gemini preview ids were replaced
    // by gemini-3.1-pro in Cursor's live roster (checked 2026-10-22).
    matches!(
        base.as_str(),
        "grok-4.3" | "gemini-3.1-pro-preview" | "gemini-3.1-pro-preview-customtools"
    ) || built_in_models(true)
        .iter()
        .any(|model| model.provider == PROVIDER_CURSOR && model.id == base && model.hidden)
}

/// Backfill curated metadata (especially reasoning options) onto models loaded
/// from a stale cache or live discovery that omitted catalog fields.
///
/// When both live and catalog expose efforts, union them so a partial live
/// picker response cannot drop catalog-advertised levels such as `max`.
pub fn enrich_models_from_catalog(mut models: Vec<ModelDescriptor>) -> Vec<ModelDescriptor> {
    let curated: HashMap<String, ModelDescriptor> = models_for_provider(PROVIDER_CURSOR, false)
        .into_iter()
        .map(|model| (model.id.clone(), model))
        .collect();
    for model in &mut models {
        let Some(curated) = curated.get(&model.id) else {
            continue;
        };

        if !curated.supported_reasoning.is_empty() {
            model.supported_reasoning =
                merge_reasoning_options(&curated.supported_reasoning, &model.supported_reasoning);
        }
        if model.default_reasoning.is_none() {
            model.default_reasoning = curated.default_reasoning.clone();
        }
        if model.context_window.is_none() {
            model.context_window = curated.context_window;
        }
        if model.name.is_empty() || model.name == model.id {
            model.name = curated.name.clone();
        }
    }
    models
}

fn merge_reasoning_options(
    preferred: &[ReasoningEffortDescriptor],
    extra: &[ReasoningEffortDescriptor],
) -> Vec<ReasoningEffortDescriptor> {
    let mut merged = preferred.to_vec();
    for option in extra {
        if !merged
            .iter()
            .any(|existing| existing.effort == option.effort)
        {
            merged.push(option.clone());
        }
    }
    merged.sort_by_key(|option| reasoning_effort_sort_key(&option.effort));
    merged
}

fn append_fast_variants(models: &mut Vec<ModelDescriptor>) {
    let known: std::collections::HashSet<String> = models.iter().map(|m| m.id.clone()).collect();
    for base_id in CURSOR_FAST_VARIANT_BASES {
        let fast_id = format!("{base_id}-fast");
        if !known.contains(*base_id) || known.contains(&fast_id) {
            continue;
        }
        let Some(base) = models.iter().find(|model| model.id == *base_id) else {
            continue;
        };
        models.push(ModelDescriptor {
            id: fast_id,
            name: format!("{} Fast", base.name),
            context_window: base.context_window,
            default_reasoning: base.default_reasoning.clone(),
            supported_reasoning: base.supported_reasoning.clone(),
        });
    }
}

/// Map a Roder/Cursor catalog model id to the bare id and `fast` flag the
/// AgentService `requested_model` block expects. Picker ids such as
/// `composer-2.5-fast` become wire id `composer-2.5` with `fast=true`.
pub fn cursor_run_model_params(model_id: &str) -> (String, bool) {
    let fast = model_id.ends_with("-fast");
    (base_model_id(model_id), fast)
}

fn reasoning_effort_sort_key(effort: &str) -> u8 {
    match effort {
        "none" => 0,
        "minimal" => 1,
        "low" => 2,
        "medium" => 3,
        "high" => 4,
        "xhigh" => 5,
        "max" => 6,
        _ => 7,
    }
}

/// Reduce a Cursor picker id to the bare model id the Run path accepts by
/// stripping the trailing effort / thinking / fast modifiers Cursor appends
/// (e.g. `claude-opus-4-8-thinking-high-fast` -> `claude-opus-4-8`).
fn base_model_id(id: &str) -> String {
    let mut s = id;
    loop {
        let trimmed = s
            .strip_suffix("-fast")
            .or_else(|| s.strip_suffix("-thinking"))
            .or_else(|| strip_effort_suffix(s))
            .unwrap_or(s);
        if trimmed == s {
            break;
        }
        s = trimmed;
    }
    s.to_string()
}

fn strip_effort_suffix(s: &str) -> Option<&str> {
    for effort in [
        "-extra-high",
        "-xhigh",
        "-medium",
        "-high",
        "-low",
        "-none",
        "-max",
    ] {
        if let Some(rest) = s.strip_suffix(effort) {
            return Some(rest);
        }
    }
    None
}

// ===== On-disk cache (mirrors the other providers) =====

#[derive(Debug, Default, Serialize, Deserialize)]
struct ModelsCacheFile {
    #[serde(default)]
    providers: BTreeMap<String, CachedProviderModels>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct CachedProviderModels {
    fetched_at: u64,
    backend_base_url: String,
    pub(crate) models: Vec<ModelDescriptor>,
}

impl CachedProviderModels {
    pub(crate) fn is_stale(&self, ttl: Duration) -> bool {
        ttl.is_zero()
            || now_unix_secs()
                .saturating_sub(self.fetched_at)
                .ge(&ttl.as_secs())
    }
}

pub(crate) fn cached_models(backend_base_url: &str) -> anyhow::Result<CachedProviderModels> {
    let cache: ModelsCacheFile = serde_json::from_str(&fs::read_to_string(cache_path())?)?;
    cache
        .providers
        .get(PROVIDER_CURSOR)
        .filter(|entry| {
            entry.backend_base_url.trim_end_matches('/') == backend_base_url.trim_end_matches('/')
        })
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("no cached models for cursor"))
}

pub(crate) fn save_cached_models(
    backend_base_url: &str,
    models: &[ModelDescriptor],
) -> anyhow::Result<()> {
    let path = cache_path();
    let mut cache = fs::read_to_string(&path)
        .ok()
        .and_then(|body| serde_json::from_str::<ModelsCacheFile>(&body).ok())
        .unwrap_or_default();
    cache.providers.insert(
        PROVIDER_CURSOR.to_string(),
        CachedProviderModels {
            fetched_at: now_unix_secs(),
            backend_base_url: backend_base_url.trim_end_matches('/').to_string(),
            models: models.to_vec(),
        },
    );
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_vec_pretty(&cache)?)?;
    Ok(())
}

pub(crate) fn cache_ttl() -> Duration {
    env_nonempty("RODER_MODELS_CACHE_TTL_SECONDS")
        .and_then(|value| value.parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(DEFAULT_MODELS_CACHE_TTL)
}

pub(crate) fn force_refresh_requested() -> bool {
    env_nonempty("RODER_MODELS_REFRESH")
        .map(|value| matches!(value.as_str(), "1" | "true" | "TRUE" | "yes" | "YES"))
        .unwrap_or(false)
}

fn cache_path() -> PathBuf {
    if let Some(path) = env_nonempty("RODER_MODELS_CACHE_PATH") {
        return PathBuf::from(path);
    }
    roder_data_dir().join("models-cache.json")
}

fn roder_data_dir() -> PathBuf {
    std::env::var_os("RODER_DATA_DIR")
        .or_else(|| std::env::var_os("RODER_CONFIG_DIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".roder")
        })
}

fn env_nonempty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
#[path = "models_tests.rs"]
mod tests;
