use super::{AppServer, internal_error, invalid_params};
use roder_protocol::{
    JsonRpcError, ProviderClearParams, ProviderClearResult, ProviderConfigureParams,
    ProviderConfigureResult,
};

impl AppServer {
    pub(crate) async fn handle_provider_configure(
        &self,
        params: ProviderConfigureParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let provider = roder_api::catalog::normalize_provider_id(params.provider.trim());
        let api_key = params.api_key.trim();
        if provider.is_empty() {
            return Err(invalid_params("provider is required"));
        }
        if api_key.is_empty() {
            return Err(invalid_params("api_key is required"));
        }
        let registry = self.runtime.registry();
        let inference_provider = registry
            .inference_engines
            .iter()
            .any(|engine| engine.id() == provider);
        let jev_tool_provider = provider == "jev"
            && registry
                .tools
                .iter()
                .any(|contributor| contributor.id() == provider);
        // Without a key the chat provider may not be registered, but image
        // generation shares its key.
        let image_key_provider = registry
            .media_generator_providers
            .iter()
            .filter_map(|images| roder_api::catalog::lookup_image_provider(images.provider_id()))
            .any(|images| images.key_provider == provider);
        if !inference_provider && !jev_tool_provider && !image_key_provider {
            return Err(invalid_params(format!("unknown provider {provider:?}")));
        }
        if !self.persist_user_config {
            return Err(internal_error(
                "provider API key persistence is disabled for this app-server",
            ));
        }
        roder_config::save_provider_api_key(&provider, api_key).map_err(internal_error)?;
        // Synthetic web search shares its inference provider key.
        if provider == "synthetic" {
            let _ = roder_config::save_web_search_provider_enabled("synthetic", true);
            let _ = self.reload_external_web_search().await;
        }
        Ok(serde_json::to_value(ProviderConfigureResult {
            provider,
            authenticated: true,
        })
        .unwrap())
    }

    pub(crate) async fn handle_provider_clear(
        &self,
        params: ProviderClearParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let provider = roder_api::catalog::normalize_provider_id(params.provider.trim());
        if provider.is_empty() {
            return Err(invalid_params("provider is required"));
        }
        if !self.persist_user_config {
            return Err(internal_error(
                "provider API key persistence is disabled for this app-server",
            ));
        }
        roder_config::delete_provider_api_key(&provider).map_err(internal_error)?;
        if provider == "synthetic" {
            let _ = self.reload_external_web_search().await;
        }
        Ok(serde_json::to_value(ProviderClearResult { provider }).unwrap())
    }
}
