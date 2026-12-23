//! Web search settings, applied to running threads as they are saved.

use roder_api::inference::HostedWebSearchMode;
use roder_config::WebSearchKeyChoice;
use roder_extension_host::{apply_web_search_config, resolve_web_search_config};
use roder_protocol::*;

use crate::server::{AppServer, internal_error, invalid_params};

const MODE_ENV: &str = "RODER_WEB_SEARCH_MODE";

impl AppServer {
    pub(crate) async fn handle_settings_set_web_search(
        &self,
        params: SettingsSetWebSearchParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let provider = params
            .external_provider
            .as_deref()
            .map(str::trim)
            .filter(|provider| !provider.is_empty());
        match provider {
            Some(provider) => self.use_external_web_search(provider, &params).await?,
            None => {
                if params.external_api_key.is_some() || params.external_api_key_from_env {
                    return Err(invalid_params(
                        "an external API key setting requires external_provider",
                    ));
                }
                if self.persist_user_config {
                    roder_config::save_web_search_mode(mode_config_value(params.mode))
                        .map_err(internal_error)?;
                }
                apply_web_search_config(self.runtime.registry(), None).map_err(internal_error)?;
                self.runtime
                    .set_hosted_web_search(params.mode)
                    .await
                    .map_err(internal_error)?;
            }
        }
        if self.persist_user_config {
            self.refresh_web_search_discovery().await;
        }
        let cfg = self.runtime.status().await;
        Ok(serde_json::to_value(SettingsSetWebSearchResult {
            web_search: web_search_settings(cfg.hosted_web_search.mode),
        })
        .unwrap())
    }

    async fn use_external_web_search(
        &self,
        provider: &str,
        params: &SettingsSetWebSearchParams,
    ) -> Result<(), JsonRpcError> {
        if !roder_extension_host::web_search_provider_built_in(provider) {
            return Err(invalid_params(format!(
                "web search provider {provider:?} is not built into this Roder distribution"
            )));
        }
        if !self.persist_user_config {
            return Err(internal_error(
                "web search provider persistence is disabled for this app-server",
            ));
        }
        let mut config = roder_config::load_config()
            .map_err(internal_error)?
            .web_search
            .unwrap_or_default();
        // The variable wins over config.toml, so this choice would not last.
        if std::env::var(MODE_ENV).is_ok_and(|mode| !mode.trim().is_empty())
            && config.mode.as_deref() != Some("external")
        {
            return Err(invalid_params(format!(
                "{MODE_ENV} overrides this setting. Unset it and restart Roder to choose a provider."
            )));
        }

        let status = roder_config::web_search_router_snapshot()
            .providers
            .into_iter()
            .find(|status| status.id == provider)
            .ok_or_else(|| invalid_params("unknown web search provider"))?;
        let env = status.api_key_env.as_deref().unwrap_or("its API key");
        let key = match (&params.external_api_key, params.external_api_key_from_env) {
            (Some(_), true) => {
                return Err(invalid_params(
                    "external_api_key and external_api_key_from_env cannot be combined",
                ));
            }
            (Some(key), false) => WebSearchKeyChoice::Save(key),
            (None, true) if !status.api_key_env_set => {
                return Err(invalid_params(format!(
                    "{env} is not set in the environment Roder started with"
                )));
            }
            (None, true) => WebSearchKeyChoice::Environment,
            (None, false) if !status.configured => {
                return Err(invalid_params(format!(
                    "{provider} needs an API key. Paste one, or set {env} and restart Roder."
                )));
            }
            (None, false) => WebSearchKeyChoice::Keep,
        };

        // Apply before saving, so a choice that cannot work is not kept.
        config
            .use_external_provider(provider, key)
            .map_err(invalid_params)?;
        let resolved = resolve_web_search_config(Some(&config)).map_err(invalid_params)?;
        apply_web_search_config(self.runtime.registry(), resolved.external.as_ref())
            .map_err(internal_error)?;
        self.runtime
            .set_hosted_web_search(resolved.hosted.mode)
            .await
            .map_err(internal_error)?;
        roder_config::save_web_search_external_provider(provider, key).map_err(internal_error)
    }

    /// Picks up a key shared with an inference provider after it changes. Like
    /// at startup, external search is off when its provider has no usable key.
    pub(crate) async fn reload_external_web_search(&self) -> anyhow::Result<()> {
        let config = roder_config::load_config()?;
        let external = resolve_web_search_config(config.web_search.as_ref())?.external;
        let registry = self.runtime.registry();
        if apply_web_search_config(registry, external.as_ref()).is_err() {
            apply_web_search_config(registry, None)?;
        }
        self.refresh_web_search_discovery().await;
        Ok(())
    }

    /// The catalog only helps the model find tools, so a stale one is not worth
    /// failing a setting that already applied.
    async fn refresh_web_search_discovery(&self) {
        let _ = self.rebuild_discovery_catalog().await;
    }
}

fn mode_config_value(mode: HostedWebSearchMode) -> &'static str {
    match mode {
        HostedWebSearchMode::Disabled => "disabled",
        HostedWebSearchMode::Cached => "cached",
        HostedWebSearchMode::Live => "live",
    }
}

/// Build the full web-search settings snapshot from the hosted mode plus the
/// external provider router state persisted in user config. Lists only the
/// providers this build includes.
pub(crate) fn web_search_settings(mode: HostedWebSearchMode) -> WebSearchSettings {
    let snapshot = roder_config::web_search_router_snapshot();
    WebSearchSettings {
        mode,
        external_enabled: snapshot.external_enabled,
        external_provider: snapshot.external_provider,
        providers: snapshot
            .providers
            .into_iter()
            .filter(|entry| roder_extension_host::web_search_provider_built_in(&entry.id))
            .map(|entry| WebSearchProviderStatus {
                id: entry.id,
                enabled: entry.enabled,
                configured: entry.configured,
                api_key_saved: entry.api_key_saved,
                api_key_env: entry.api_key_env,
                api_key_env_set: entry.api_key_env_set,
                active: entry.active,
            })
            .collect(),
    }
}
