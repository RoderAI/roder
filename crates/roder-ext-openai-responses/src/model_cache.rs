//! OpenAI-compatible `/models` discovery and on-disk cache helpers.

use std::collections::BTreeMap;
use std::fs;
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use roder_api::catalog::{
    OPENROUTER_REASONING, PROVIDER_FIREWORKS, PROVIDER_OPENAI, PROVIDER_OPENROUTER, PROVIDER_XAI,
    REASONING_MEDIUM, is_retired_astra_model, lookup_provider_model,
};
use roder_api::inference::{ModelDescriptor, ReasoningEffortDescriptor};
use serde::{Deserialize, Serialize};

const DEFAULT_MODELS_CACHE_TTL: Duration = Duration::from_secs(6 * 60 * 60);
/// How long to leave a provider alone after its refresh fails.
const REFRESH_RETRY_DELAY: Duration = Duration::from_secs(60);

#[derive(Debug, Deserialize)]
pub struct ModelsResponse {
    #[serde(default)]
    data: Vec<ModelEntry>,
}

#[derive(Debug, Deserialize)]
pub struct ModelEntry {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    context_length: Option<u32>,
    /// OpenRouter lists the request parameters each route honours. Other
    /// OpenAI-compatible `/models` endpoints omit the field.
    #[serde(default)]
    supported_parameters: Vec<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct ModelsCacheFile {
    #[serde(default)]
    /// Kept as raw JSON so one unreadable entry cannot discard the others.
    providers: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedProviderModels {
    pub fetched_at: u64,
    pub base_url: String,
    pub models: Vec<ModelDescriptor>,
}

impl CachedProviderModels {
    pub fn is_stale(&self, ttl: Duration) -> bool {
        ttl.is_zero()
            || now_unix_secs()
                .saturating_sub(self.fetched_at)
                .ge(&ttl.as_secs())
    }
}

pub async fn discover_models(
    base_url: &str,
    api_key: Option<&str>,
) -> anyhow::Result<Vec<ModelDescriptor>> {
    discover_models_for_provider(infer_provider_from_base_url(base_url), base_url, api_key).await
}

pub async fn discover_models_for_provider(
    provider_id: &str,
    base_url: &str,
    api_key: Option<&str>,
) -> anyhow::Result<Vec<ModelDescriptor>> {
    let client = roder_http_kit::shared_http_client();
    let mut last_error = None;
    for url in model_discovery_urls(base_url) {
        let mut request = client.get(&url).timeout(Duration::from_secs(8));
        if let Some(api_key) = api_key {
            request = request.bearer_auth(api_key);
        }
        match request.send().await {
            Ok(response) if response.status().is_success() => {
                let body: ModelsResponse = response.json().await?;
                let models = models_from_response(provider_id, body);
                if !models.is_empty() {
                    return Ok(models);
                }
                last_error = Some(anyhow::anyhow!(
                    "model discovery returned no models at {url}"
                ));
            }
            Ok(response) => {
                last_error = Some(anyhow::anyhow!(
                    "model discovery failed at {url}: {}",
                    response.status()
                ));
            }
            Err(err) => {
                last_error = Some(anyhow::anyhow!("model discovery failed at {url}: {err}"));
            }
        }
    }
    Err(last_error.unwrap_or_else(|| anyhow::anyhow!("model discovery failed")))
}

fn infer_provider_from_base_url(base_url: &str) -> &'static str {
    let lower = base_url.to_ascii_lowercase();
    if lower.contains("api.x.ai") {
        PROVIDER_XAI
    } else if lower.contains("openrouter.ai") {
        PROVIDER_OPENROUTER
    } else if lower.contains("fireworks.ai") {
        PROVIDER_FIREWORKS
    } else {
        PROVIDER_OPENAI
    }
}

fn model_discovery_urls(base_url: &str) -> Vec<String> {
    let base = base_url.trim_end_matches('/');
    vec![format!("{base}/models"), format!("{base}/v1/models")]
}

fn models_from_response(provider_id: &str, body: ModelsResponse) -> Vec<ModelDescriptor> {
    body.data
        .into_iter()
        .filter_map(|model| {
            let id = model.id.trim();
            if id.is_empty() || is_retired_astra_model(provider_id, id) {
                return None;
            }
            // Prefer built-in catalog metadata (context window + reasoning
            // ladder including max/ultra) when we already know the model id;
            // discovery responses never carry effort menus.
            if let Some(catalog) = lookup_provider_model(provider_id, id) {
                return Some(ModelDescriptor::from(catalog));
            }
            // Routes outside the built-in catalog still advertise whether they
            // reason, so surface the effort ladder instead of pinning the model
            // to "reasoning none".
            let reasoning_capable = model
                .supported_parameters
                .iter()
                .any(|parameter| parameter == "reasoning" || parameter == "include_reasoning");
            let supported_reasoning = if reasoning_capable {
                OPENROUTER_REASONING
                    .iter()
                    .map(|option| ReasoningEffortDescriptor {
                        effort: option.effort.to_string(),
                        description: option.description.to_string(),
                    })
                    .collect()
            } else {
                Vec::new()
            };
            Some(ModelDescriptor {
                id: id.to_string(),
                name: model.name.unwrap_or_else(|| id.to_string()),
                context_window: model.context_length,
                default_reasoning: reasoning_capable.then(|| REASONING_MEDIUM.to_string()),
                supported_reasoning,
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy)]
enum RefreshState {
    InFlight,
    RetryAt(Instant),
}

type RefreshKey = (String, String);

static REFRESHES: Mutex<BTreeMap<RefreshKey, RefreshState>> = Mutex::new(BTreeMap::new());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Releases the refresh slot on drop, including when the task is cancelled.
struct RefreshSlot {
    key: RefreshKey,
    failed: bool,
}

impl RefreshSlot {
    fn claim(provider_id: &str, base_url: &str) -> Option<Self> {
        let key = (provider_id.to_string(), base_url.to_string());
        let mut refreshes = lock(&REFRESHES);
        match refreshes.get(&key) {
            Some(RefreshState::InFlight) => return None,
            Some(RefreshState::RetryAt(at)) if Instant::now() < *at => return None,
            _ => {}
        }
        refreshes.insert(key.clone(), RefreshState::InFlight);
        Some(Self { key, failed: false })
    }
}

impl Drop for RefreshSlot {
    fn drop(&mut self) {
        let mut refreshes = lock(&REFRESHES);
        if self.failed {
            let retry = RefreshState::RetryAt(Instant::now() + REFRESH_RETRY_DELAY);
            refreshes.insert(self.key.clone(), retry);
        } else {
            refreshes.remove(&self.key);
        }
    }
}

/// Return the models cached on disk without waiting for the network.
///
/// When the entry is missing or stale and `can_refresh` is set, `refresh` runs
/// in the background and its result is there for the next call. `None` means
/// nothing is cached yet, so callers should use their built-in catalog.
pub fn lazy_cached_models<F>(
    provider_id: &str,
    base_url: &str,
    can_refresh: bool,
    refresh: F,
) -> Option<Vec<ModelDescriptor>>
where
    F: Future<Output = anyhow::Result<Vec<ModelDescriptor>>> + Send + 'static,
{
    let cached = cached_models(provider_id, base_url).ok();
    let wants_refresh = can_refresh
        && (force_refresh_requested()
            || cached
                .as_ref()
                .is_none_or(|entry| entry.is_stale(cache_ttl())));
    if wants_refresh && let Some(slot) = RefreshSlot::claim(provider_id, base_url) {
        tokio::spawn(async move {
            // Bind the whole slot: capturing only its fields would skip the drop.
            let mut slot = slot;
            let saved = match refresh.await {
                Ok(models) => save_cached_models(&slot.key.0, &slot.key.1, &models),
                Err(err) => Err(err),
            };
            slot.failed = saved.is_err();
        });
    }
    cached
        .map(|entry| entry.models)
        .filter(|models| !models.is_empty())
}

pub fn cached_models(provider_id: &str, base_url: &str) -> anyhow::Result<CachedProviderModels> {
    let cache: ModelsCacheFile = serde_json::from_str(&fs::read_to_string(cache_path())?)?;
    let mut entry = cache
        .providers
        .get(provider_id)
        .and_then(|entry| CachedProviderModels::deserialize(entry).ok())
        .filter(|entry| entry.base_url.trim_end_matches('/') == base_url.trim_end_matches('/'))
        .ok_or_else(|| anyhow::anyhow!("no cached models for {provider_id}"))?;
    entry
        .models
        .retain(|model| !is_retired_astra_model(provider_id, &model.id));
    Ok(entry)
}

pub fn save_cached_models(
    provider_id: &str,
    base_url: &str,
    models: &[ModelDescriptor],
) -> anyhow::Result<()> {
    static WRITES: Mutex<()> = Mutex::new(());
    // Refreshes finish concurrently and each rewrites the whole file.
    let _write = lock(&WRITES);
    let path = cache_path();
    let mut cache = fs::read_to_string(&path)
        .ok()
        .and_then(|body| serde_json::from_str::<ModelsCacheFile>(&body).ok())
        .unwrap_or_default();
    cache.providers.insert(
        provider_id.to_string(),
        serde_json::to_value(CachedProviderModels {
            fetched_at: now_unix_secs(),
            base_url: base_url.trim_end_matches('/').to_string(),
            models: models.to_vec(),
        })?,
    );
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    // Rename into place so readers never see a partial file.
    let temp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    fs::write(&temp, serde_json::to_vec_pretty(&cache)?)?;
    fs::rename(&temp, &path)?;
    Ok(())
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

pub fn cache_ttl() -> Duration {
    env_nonempty("RODER_MODELS_CACHE_TTL_SECONDS")
        .or_else(|| env_nonempty("RODER_OPENCODE_MODELS_CACHE_TTL_SECONDS"))
        .and_then(|value| value.parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(DEFAULT_MODELS_CACHE_TTL)
}

pub fn force_refresh_requested() -> bool {
    env_nonempty("RODER_MODELS_REFRESH")
        .or_else(|| env_nonempty("RODER_OPENCODE_MODELS_REFRESH"))
        .map(|value| matches!(value.as_str(), "1" | "true" | "TRUE" | "yes" | "YES"))
        .unwrap_or(false)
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
