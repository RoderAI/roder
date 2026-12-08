use roder_api::catalog::{built_in_model_profile, normalize_provider_id};
use roder_api::inference::InferenceProviderContext;
use roder_api::inference_routing::ModelSelectionMode;
use roder_api::{BACKEND_RODER, ModelRef, is_built_in_backend, normalize_backend_id};
use roder_core::Runtime;
use roder_protocol::*;
use time::OffsetDateTime;

use crate::handlers::auth::provider_auth_status;
use crate::router::RpcRouter;
use crate::server::{AppServer, ProtocolThreadModelSelection, internal_error, invalid_params};

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .no_params("providers/list", |s| Box::pin(s.handle_providers_list()))
        .typed("providers/configure", |s, p| {
            Box::pin(s.handle_provider_configure(p))
        })
        .typed("providers/clear", |s, p| {
            Box::pin(s.handle_provider_clear(p))
        })
        .typed("providers/select", |s, p| {
            Box::pin(s.handle_provider_select(p))
        })
        .no_params("model/list", |s| Box::pin(s.handle_model_list()))
        .typed("model/select", |s, p| Box::pin(s.handle_model_select(p)))
        .typed("inference/routing/metrics", |s, p| {
            Box::pin(s.handle_inference_routing_metrics(p))
        })
        .typed("inference/routing/status", |s, p| {
            Box::pin(s.handle_inference_routing_status(p))
        })
        .no_params("speech/providers/list", |s| {
            Box::pin(s.handle_speech_providers_list())
        })
        .no_params("speech/synthesis/providers/list", |s| {
            Box::pin(s.handle_speech_synthesis_providers_list())
        })
        .typed("speech/synthesize", |s, p| {
            Box::pin(s.handle_speech_synthesize(p))
        })
        .typed("speech/transcribe", |s, p| {
            Box::pin(s.handle_speech_transcribe(p))
        });
}

impl AppServer {
    pub(crate) async fn provider_descriptors(&self) -> Vec<ProviderDescriptor> {
        let mut providers = Vec::new();
        let cfg = self.runtime.status().await;
        for engine in &self.runtime.registry().inference_engines {
            let id = engine.id();
            let metadata = engine.metadata();
            let (authenticated, auth_detail) = provider_auth_status(&id, &metadata).await;
            let mut models = engine
                .list_models(InferenceProviderContext { provider_id: &id })
                .await
                .unwrap_or_default();
            for model in &mut models {
                if matches!(id.as_str(), "openai" | "codex")
                    && model.id.starts_with("gpt-")
                    && let Some(window) = roder_api::catalog::effective_model_context_window(
                        &id,
                        &model.id,
                        cfg.model_context_window,
                    )
                {
                    model.context_window = Some(window);
                }
            }
            providers.push(ProviderDescriptor {
                id,
                name: metadata.name,
                description: metadata.description,
                auth_type: metadata.auth_type,
                auth_label: metadata.auth_label,
                authenticated,
                auth_detail,
                recommended: metadata.recommended,
                sort_order: metadata.sort_order,
                capabilities: engine.capabilities(),
                models,
            });
        }
        providers.sort_by(|a, b| {
            a.sort_order
                .cmp(&b.sort_order)
                .then_with(|| a.name.cmp(&b.name))
        });
        providers
    }

    pub(crate) async fn default_protocol_model_selection(&self) -> ProtocolThreadModelSelection {
        if let Some(selection) = self.protocol_default_model.read().await.clone() {
            return selection;
        }
        let cfg = self.runtime.status().await;
        let reasoning = Runtime::effective_reasoning_for_config(&cfg);
        ProtocolThreadModelSelection::manual(
            cfg.default_provider,
            cfg.default_model,
            Some(reasoning),
        )
    }

    async fn handle_providers_list(&self) -> Result<serde_json::Value, JsonRpcError> {
        let providers = self.provider_descriptors().await;
        let cfg = self.runtime.status().await;
        let routing_options = self.selectable_routing_options(&cfg.inference_router).await;
        let selection = self.default_protocol_model_selection().await;
        let active_reasoning = match selection.reasoning.clone() {
            Some(reasoning) => reasoning,
            None => self.runtime.effective_reasoning().await,
        };
        Ok(serde_json::to_value(ProvidersListResult {
            active_backend: BACKEND_RODER.to_string(),
            active_provider: selection.provider,
            active_model: selection.model,
            active_reasoning,
            selection_mode: Some(selection.selection_mode),
            routing_options,
            providers,
        })
        .unwrap())
    }

    pub(crate) async fn resolve_manual_model_selection(
        &self,
        provider: String,
        model: Option<String>,
        reasoning: Option<String>,
        update_default: bool,
    ) -> Result<(ProtocolThreadModelSelection, String), JsonRpcError> {
        let cfg = if update_default {
            self.runtime
                .select_provider(provider, model, reasoning)
                .await
                .map_err(internal_error)?
        } else {
            self.runtime
                .preview_provider_selection(provider, model, reasoning)
                .await
                .map_err(internal_error)?
        };
        let model_profile = active_model_profile_label(&cfg);
        let reasoning = Runtime::effective_reasoning_for_config(&cfg);
        Ok((
            ProtocolThreadModelSelection::manual(
                cfg.default_provider,
                cfg.default_model,
                Some(reasoning),
            ),
            model_profile,
        ))
    }

    async fn resolve_auto_model_selection(
        &self,
        option_id: &str,
    ) -> Result<(ProtocolThreadModelSelection, String), JsonRpcError> {
        let cfg = self.runtime.status().await;
        let options = self.selectable_routing_options(&cfg.inference_router).await;
        let option = if option_id.eq_ignore_ascii_case(roder_api::catalog::MODEL_AUTO) {
            options
                .iter()
                .find(|option| option.id == "local:auto")
                .or_else(|| options.first())
                .cloned()
        } else {
            options.into_iter().find(|option| option.id == option_id)
        }
        .ok_or_else(|| {
            invalid_params(format!(
                "unknown or unavailable routing option {option_id:?}"
            ))
        })?;
        let cfg = self
            .runtime
            .preview_provider_selection(
                option.baseline.provider.clone(),
                Some(option.baseline.model.clone()),
                option.reasoning.clone(),
            )
            .await
            .map_err(internal_error)?;
        let model_profile = active_model_profile_label(&cfg);
        let reasoning = Runtime::effective_reasoning_for_config(&cfg);
        let mut selection_mode = option.selection_mode();
        if let ModelSelectionMode::Auto {
            reasoning: mode_reasoning,
            ..
        } = &mut selection_mode
            && mode_reasoning.is_none()
        {
            *mode_reasoning = Some(reasoning);
        }
        Ok((
            ProtocolThreadModelSelection::from_selection_mode(selection_mode),
            model_profile,
        ))
    }

    pub(crate) async fn resolve_model_select_choice(
        &self,
        selection: ModelSelectChoice,
        update_default: bool,
    ) -> Result<(ProtocolThreadModelSelection, String), JsonRpcError> {
        match selection {
            ModelSelectChoice::Manual {
                backend,
                provider,
                model,
                reasoning,
            } => {
                let (provider, model) =
                    resolve_native_backend_provider_model(backend, provider, model)?;
                self.resolve_manual_model_selection(provider, model, reasoning, update_default)
                    .await
            }
            ModelSelectChoice::Auto { option_id } => {
                self.resolve_auto_model_selection(&option_id).await
            }
        }
    }

    pub(crate) async fn set_thread_model_selection(
        &self,
        thread_id: &str,
        selection: ProtocolThreadModelSelection,
    ) -> Result<(), JsonRpcError> {
        self.runtime
            .set_thread_selection_mode(&thread_id.to_string(), selection.selection_mode.clone())
            .await
            .map_err(internal_error)?;
        self.protocol_thread_models
            .write()
            .await
            .insert(thread_id.to_string(), selection.clone());
        if let Some(thread) = self.protocol_threads.write().await.get_mut(thread_id) {
            thread.model_provider = selection.provider;
            thread.model = selection.model;
            thread.selection_mode = Some(selection.selection_mode);
            thread.updated_at = OffsetDateTime::now_utc().unix_timestamp();
        }
        Ok(())
    }

    pub(crate) async fn set_default_model_selection(
        &self,
        selection: ProtocolThreadModelSelection,
    ) {
        *self.protocol_default_model.write().await = Some(selection);
    }

    async fn handle_model_list(&self) -> Result<serde_json::Value, JsonRpcError> {
        let cfg = self.runtime.status().await;
        let mut models = Vec::new();
        for engine in &self.runtime.registry().inference_engines {
            let provider_id = engine.id();
            let provider_models = engine
                .list_models(InferenceProviderContext {
                    provider_id: &provider_id,
                })
                .await
                .unwrap_or_default();
            for model in provider_models {
                let model_id = model.id;
                models.push(Model {
                    is_default: provider_id == cfg.default_provider
                        && model_id == cfg.default_model,
                    id: model_id,
                    name: model.name,
                    backend: BACKEND_RODER.to_string(),
                    model_provider: provider_id.clone(),
                    default_reasoning_effort: model.default_reasoning,
                    reasoning_efforts: model
                        .supported_reasoning
                        .into_iter()
                        .map(|effort| effort.effort)
                        .collect(),
                });
            }
        }
        Ok(serde_json::to_value(ModelListResult { models }).unwrap())
    }

    async fn handle_provider_select(
        &self,
        params: ProviderSelectParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let thread_id = params.thread_id.clone();
        let (provider, model) =
            resolve_native_backend_provider_model(params.backend, params.provider, params.model)?;
        let previous_model = if let Some(thread_id) = thread_id.as_deref() {
            self.protocol_thread_model(thread_id).await
        } else {
            None
        };
        let (selection, model_profile) = self
            .resolve_manual_model_selection(provider, model, params.reasoning, thread_id.is_none())
            .await?;
        let model_switch_summary = previous_model
            .filter(|previous| {
                previous.provider != selection.provider || previous.model != selection.model
            })
            .map(|previous| {
                format!(
                    "Model switch summary: previous profile {}/{}/{}. Current profile {}/{}/{}.",
                    BACKEND_RODER,
                    previous.provider,
                    previous.model,
                    BACKEND_RODER,
                    selection.provider,
                    model_profile
                )
            });
        let reasoning = match selection.reasoning.clone() {
            Some(reasoning) => reasoning,
            None => self.runtime.effective_reasoning().await,
        };
        if let Some(thread_id) = thread_id.as_ref() {
            self.set_thread_model_selection(thread_id, selection.clone())
                .await?;
        } else {
            self.set_default_model_selection(selection.clone()).await;
        }
        if thread_id.is_none() && self.persist_user_config {
            roder_config::save_default_model_ref_reasoning(
                &ModelRef::roder(&selection.provider, &selection.model),
                Some(reasoning.as_str()),
            )
            .map_err(internal_error)?;
        }
        Ok(serde_json::to_value(ProviderSelectResult {
            backend: BACKEND_RODER.to_string(),
            provider: selection.provider,
            model: selection.model,
            reasoning,
            model_profile: Some(model_profile),
            model_switch_summary,
        })
        .unwrap())
    }

    async fn handle_model_select(
        &self,
        params: ModelSelectParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let thread_id = params.thread_id.clone();
        let previous_model = if let Some(thread_id) = thread_id.as_deref() {
            self.protocol_thread_model(thread_id).await
        } else {
            Some(self.default_protocol_model_selection().await)
        };
        let is_manual = matches!(&params.selection, ModelSelectChoice::Manual { .. });
        let (selection, model_profile) = self
            .resolve_model_select_choice(params.selection, thread_id.is_none() && is_manual)
            .await?;
        let model_switch_summary = previous_model
            .filter(|previous| {
                previous.provider != selection.provider || previous.model != selection.model
            })
            .map(|previous| {
                format!(
                    "Model switch summary: previous profile {}/{}/{}. Current profile {}/{}/{}.",
                    BACKEND_RODER,
                    previous.provider,
                    previous.model,
                    BACKEND_RODER,
                    selection.provider,
                    model_profile
                )
            });
        let reasoning = match selection.reasoning.clone() {
            Some(reasoning) => reasoning,
            None => self.runtime.effective_reasoning().await,
        };
        if let Some(thread_id) = thread_id.as_ref() {
            self.set_thread_model_selection(thread_id, selection.clone())
                .await?;
        } else {
            self.set_default_model_selection(selection.clone()).await;
        }
        if thread_id.is_none() && is_manual && self.persist_user_config {
            roder_config::save_default_model_ref_reasoning(
                &ModelRef::roder(&selection.provider, &selection.model),
                Some(reasoning.as_str()),
            )
            .map_err(internal_error)?;
        }
        Ok(serde_json::to_value(ModelSelectResult {
            selection_mode: selection.selection_mode,
            backend: BACKEND_RODER.to_string(),
            provider: selection.provider,
            model: selection.model,
            reasoning,
            model_profile: Some(model_profile),
            model_switch_summary,
        })
        .unwrap())
    }
}

pub(crate) fn resolve_native_backend_provider_model(
    backend: Option<String>,
    provider: String,
    model: Option<String>,
) -> Result<(String, Option<String>), JsonRpcError> {
    if let Some(requested_backend) = backend
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let normalized = normalize_backend_id(requested_backend);
        if normalized != BACKEND_RODER {
            return Err(invalid_params(format!(
                "native app-server only supports backend {BACKEND_RODER:?}, got {normalized:?}"
            )));
        }
    }

    let trimmed_provider = provider.trim();
    let trimmed_model = model
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    if let Some(raw_model) = trimmed_model
        && let Ok(model_ref) = ModelRef::parse(raw_model)
        && is_built_in_backend(&model_ref.backend)
    {
        if !model_ref.is_roder() {
            return Err(invalid_params(format!(
                "native app-server only supports backend {BACKEND_RODER:?}, got {:?}",
                model_ref.backend
            )));
        }
        if !trimmed_provider.is_empty()
            && normalize_provider_id(trimmed_provider) != model_ref.provider
        {
            return Err(invalid_params(format!(
                "provider {trimmed_provider:?} conflicts with model reference {model_ref}"
            )));
        }
        return Ok((model_ref.provider, Some(model_ref.model_id)));
    }

    if !trimmed_provider.is_empty()
        && let Ok(model_ref) = ModelRef::parse(trimmed_provider)
        && is_built_in_backend(&model_ref.backend)
    {
        if !model_ref.is_roder() {
            return Err(invalid_params(format!(
                "native app-server only supports backend {BACKEND_RODER:?}, got {:?}",
                model_ref.backend
            )));
        }
        if let Some(raw_model) = trimmed_model
            && raw_model != model_ref.model_id
        {
            return Err(invalid_params(format!(
                "model {raw_model:?} conflicts with model reference {model_ref}"
            )));
        }
        return Ok((model_ref.provider, Some(model_ref.model_id)));
    }

    Ok((provider, model))
}

pub(crate) fn active_model_profile_label(cfg: &roder_core::RuntimeConfig) -> String {
    let model_ref = ModelRef::roder(&cfg.default_provider, &cfg.default_model);
    cfg.model_profiles
        .get(&model_ref)
        .cloned()
        .or_else(|| built_in_model_profile(&model_ref))
        .map(|profile| profile.model)
        .unwrap_or_else(|| cfg.default_model.clone())
}

pub(crate) fn non_empty(value: String) -> Option<String> {
    let value = value.trim().to_string();
    (!value.is_empty()).then_some(value)
}

#[cfg(test)]
#[path = "provider_tests.rs"]
mod tests;
