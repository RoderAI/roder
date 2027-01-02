use roder_api::inference::{InferenceProviderMetadata, ProviderAuthType};
use roder_protocol::*;

use crate::handlers::provider::non_empty;
use crate::router::RpcRouter;
use crate::server::{AppServer, internal_error};

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .no_params("auth/codex/login", |s| {
            Box::pin(s.handle_codex_auth_login())
        })
        .no_params("auth/codex/status", |s| {
            Box::pin(s.handle_codex_auth_status())
        })
        .no_params("auth/codex/logout", |s| {
            Box::pin(s.handle_codex_auth_logout())
        })
        .no_params("auth/supergrok/login", |s| {
            Box::pin(s.handle_supergrok_auth_login())
        })
        .no_params("auth/supergrok/status", |s| {
            Box::pin(s.handle_supergrok_auth_status())
        })
        .no_params("auth/supergrok/logout", |s| {
            Box::pin(s.handle_supergrok_auth_logout())
        });

    #[cfg(feature = "kimi-code")]
    router
        .no_params("auth/kimi-code/login", |s| {
            Box::pin(s.handle_kimi_code_auth_login())
        })
        .no_params("auth/kimi-code/status", |s| {
            Box::pin(s.handle_kimi_code_auth_status())
        })
        .no_params("auth/kimi-code/logout", |s| {
            Box::pin(s.handle_kimi_code_auth_logout())
        });

    #[cfg(feature = "roder-cloud")]
    router
        .no_params("auth/roder-cloud/login", |s| {
            Box::pin(s.handle_roder_cloud_auth_login())
        })
        .no_params("auth/roder-cloud/status", |s| {
            Box::pin(s.handle_roder_cloud_auth_status())
        })
        .no_params("auth/roder-cloud/logout", |s| {
            Box::pin(s.handle_roder_cloud_auth_logout())
        });
}

impl AppServer {
    async fn handle_codex_auth_login(&self) -> Result<serde_json::Value, JsonRpcError> {
        if !self.persist_user_config {
            return Err(internal_error(
                "codex auth persistence is disabled for this app-server",
            ));
        }
        let tokens = roder_codex_auth::login().await.map_err(internal_error)?;
        Ok(serde_json::to_value(ProviderAuthResult {
            signed_in: true,
            account_id: non_empty(tokens.account_id),
        })
        .unwrap())
    }

    async fn handle_codex_auth_status(&self) -> Result<serde_json::Value, JsonRpcError> {
        let signed_in = roder_codex_auth::status().await.map_err(internal_error)?;
        Ok(serde_json::to_value(ProviderAuthResult {
            signed_in: signed_in.is_some(),
            account_id: signed_in.and_then(|tokens| non_empty(tokens.account_id)),
        })
        .unwrap())
    }

    async fn handle_codex_auth_logout(&self) -> Result<serde_json::Value, JsonRpcError> {
        if !self.persist_user_config {
            return Err(internal_error(
                "codex auth persistence is disabled for this app-server",
            ));
        }
        roder_codex_auth::logout().map_err(internal_error)?;
        Ok(serde_json::to_value(ProviderAuthResult {
            signed_in: false,
            account_id: None,
        })
        .unwrap())
    }

    async fn handle_supergrok_auth_login(&self) -> Result<serde_json::Value, JsonRpcError> {
        if !self.persist_user_config {
            return Err(internal_error(
                "supergrok auth persistence is disabled for this app-server",
            ));
        }
        let (tokens, _email) = roder_supergrok_auth::device_flow()
            .await
            .map_err(internal_error)?;
        Ok(serde_json::to_value(ProviderAuthResult {
            signed_in: true,
            account_id: non_empty(tokens.email),
        })
        .unwrap())
    }

    async fn handle_supergrok_auth_status(&self) -> Result<serde_json::Value, JsonRpcError> {
        let signed_in = roder_supergrok_auth::status()
            .await
            .map_err(internal_error)?;
        Ok(serde_json::to_value(ProviderAuthResult {
            signed_in: signed_in.is_some(),
            account_id: signed_in.and_then(|account| non_empty(account.email)),
        })
        .unwrap())
    }

    async fn handle_supergrok_auth_logout(&self) -> Result<serde_json::Value, JsonRpcError> {
        if !self.persist_user_config {
            return Err(internal_error(
                "supergrok auth persistence is disabled for this app-server",
            ));
        }
        roder_supergrok_auth::logout()
            .await
            .map_err(internal_error)?;
        // Grok Build's own xAI sign-in may still be in use.
        self.handle_supergrok_auth_status().await
    }

    #[cfg(feature = "kimi-code")]
    async fn handle_kimi_code_auth_login(&self) -> Result<serde_json::Value, JsonRpcError> {
        if !self.persist_user_config {
            return Err(internal_error(
                "kimi-code auth persistence is disabled for this app-server",
            ));
        }
        roder_ext_kimi_code::device_flow()
            .await
            .map_err(internal_error)?;
        Ok(serde_json::to_value(ProviderAuthResult {
            signed_in: true,
            account_id: None,
        })
        .unwrap())
    }

    #[cfg(feature = "kimi-code")]
    async fn handle_kimi_code_auth_status(&self) -> Result<serde_json::Value, JsonRpcError> {
        let api_key_configured =
            roder_config::provider_api_key(roder_api::catalog::PROVIDER_KIMI_CODE).is_some()
                || std::env::var("KIMI_CODE_API_KEY")
                    .ok()
                    .is_some_and(|value| !value.trim().is_empty())
                || std::env::var("RODER_KIMI_CODE_API_KEY")
                    .ok()
                    .is_some_and(|value| !value.trim().is_empty());
        if api_key_configured {
            return Ok(serde_json::to_value(ProviderAuthResult {
                signed_in: true,
                account_id: Some("API key configured".to_string()),
            })
            .unwrap());
        }
        let signed_in = roder_ext_kimi_code::status()
            .await
            .map_err(internal_error)?;
        Ok(serde_json::to_value(ProviderAuthResult {
            signed_in: signed_in.is_some(),
            account_id: None,
        })
        .unwrap())
    }

    #[cfg(feature = "kimi-code")]
    async fn handle_kimi_code_auth_logout(&self) -> Result<serde_json::Value, JsonRpcError> {
        if !self.persist_user_config {
            return Err(internal_error(
                "kimi-code auth persistence is disabled for this app-server",
            ));
        }
        roder_ext_kimi_code::logout().map_err(internal_error)?;
        roder_config::delete_provider_api_key(roder_api::catalog::PROVIDER_KIMI_CODE)
            .map_err(internal_error)?;
        Ok(serde_json::to_value(ProviderAuthResult {
            signed_in: false,
            account_id: None,
        })
        .unwrap())
    }
}

pub(crate) async fn provider_auth_status(
    provider_id: &str,
    metadata: &InferenceProviderMetadata,
) -> (bool, Option<String>) {
    match metadata.auth_type {
        ProviderAuthType::None => (true, None),
        ProviderAuthType::ApiKey => {
            let configured = if let Ok(cfg) = roder_config::load_config() {
                if let Some(p) = cfg.providers.get(provider_id) {
                    p.api_key.is_some()
                        || p.api_key_env
                            .as_ref()
                            .is_some_and(|var| std::env::var(var).is_ok())
                } else {
                    metadata.auth_configured.unwrap_or(true)
                }
            } else {
                metadata.auth_configured.unwrap_or(true)
            };
            (configured, metadata.auth_label.clone())
        }
        ProviderAuthType::OAuth if provider_id == roder_api::catalog::PROVIDER_CODEX => {
            match roder_codex_auth::status().await {
                Ok(Some(tokens)) if !tokens.account_id.is_empty() => {
                    (true, Some(tokens.account_id))
                }
                Ok(Some(_)) => (true, None),
                Ok(None) | Err(_) => (false, None),
            }
        }
        ProviderAuthType::OAuth if provider_id == roder_api::catalog::PROVIDER_SUPERGROK => {
            match roder_supergrok_auth::status().await {
                Ok(Some(account)) if !account.email.is_empty() => (true, Some(account.email)),
                Ok(Some(_)) => (true, None),
                Ok(None) | Err(_) => (false, None),
            }
        }
        #[cfg(feature = "kimi-code")]
        ProviderAuthType::OAuth if provider_id == roder_api::catalog::PROVIDER_KIMI_CODE => {
            if metadata.auth_configured == Some(true) {
                return (true, metadata.auth_label.clone());
            }
            match roder_ext_kimi_code::status().await {
                Ok(Some(_)) => (true, metadata.auth_label.clone()),
                Ok(None) | Err(_) => (false, metadata.auth_label.clone()),
            }
        }
        // The engine knows its own key, whether saved or from the environment.
        ProviderAuthType::OAuth if provider_id == roder_api::catalog::PROVIDER_RODER_CLOUD => (
            metadata.auth_configured == Some(true),
            metadata.auth_label.clone(),
        ),
        ProviderAuthType::OAuth => (false, metadata.auth_label.clone()),
    }
}
