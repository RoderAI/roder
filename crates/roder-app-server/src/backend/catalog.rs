use super::model_ref::{
    backend_name, parse_backend_selection, provider_display_name, split_backend_model,
};
use super::*;
use roder_api::BACKEND_PI;
use roder_api::backend::BackendModel;
use roder_api::catalog::normalize_provider_id;
use roder_api::inference::{
    InferenceCapabilities, ModelDescriptor, ProviderAuthType, ReasoningEffortDescriptor,
};
use roder_api::inference_routing::ModelSelectionMode;
use roder_protocol::{
    Model, ModelListResult, ModelSelectResult, ProviderDescriptor, ProviderSelectResult,
    ProvidersListResult,
};
use std::time::{Duration, Instant};

const MODEL_CATALOG_TTL: Duration = Duration::from_secs(30);

pub(super) struct BackendModelCatalog {
    loaded: Instant,
    models: Vec<BackendModel>,
}

impl AgentBackendBridge {
    async fn catalog_models(
        &self,
        selection: Option<(&str, &str)>,
    ) -> anyhow::Result<Vec<BackendModel>> {
        // Only reuse models we've already advertised. Listings and unknown
        // selections still query the backend so newly added models are found.
        if let Some((provider, model)) = selection
            && let Some(catalog) = &*self.model_catalog.read().await
            && catalog.loaded.elapsed() < MODEL_CATALOG_TTL
            && catalog.models.iter().any(|candidate| {
                candidate.id == model && normalize_provider_id(&candidate.provider) == provider
            })
        {
            return Ok(catalog.models.clone());
        }
        let models = self.backend.list_models(std::env::current_dir()?).await?;
        *self.model_catalog.write().await = Some(BackendModelCatalog {
            loaded: Instant::now(),
            models: models.clone(),
        });
        Ok(models)
    }

    async fn catalog(
        &self,
        selection: Option<(&str, &str)>,
    ) -> anyhow::Result<(Vec<BackendModel>, String, String, String)> {
        let models = self.catalog_models(selection).await?;
        let selected = self.selected_model.read().await.clone();
        let default = models
            .iter()
            .find(|model| model.is_default)
            .or_else(|| models.first());
        let provider = selected
            .as_ref()
            .map(|entry| entry.provider.clone())
            .or_else(|| default.map(|model| normalize_provider_id(&model.provider)))
            .unwrap_or_else(|| split_backend_model(self.backend.id(), "", &models).0);
        let model = selected
            .as_ref()
            .map(|entry| entry.model.clone())
            .or_else(|| default.map(|model| model.id.clone()))
            .unwrap_or_default();
        let reasoning = selected
            .map(|entry| entry.reasoning)
            .or_else(|| default.map(|model| model.default_reasoning.clone()))
            .unwrap_or_else(|| "medium".into());
        Ok((models, provider, model, reasoning))
    }

    pub(super) async fn initialize(&self) -> anyhow::Result<Value> {
        let (_, provider, model, _) = self.catalog(None).await?;
        Ok(serde_json::to_value(roder_protocol::InitializeResult {
            backend: self.backend.id().into(),
            provider,
            model,
            cwd: Some(std::env::current_dir()?.display().to_string()),
            backend_capabilities: self
                .backend
                .has_terminal()
                .then_some(roder_protocol::AgentBackendCapabilities { terminal: true }),
        })?)
    }

    pub(super) async fn models(&self) -> anyhow::Result<Value> {
        let (models, active_provider, active_model, _) = self.catalog(None).await?;
        Ok(serde_json::to_value(ModelListResult {
            models: models
                .into_iter()
                .map(|model| {
                    let provider = normalize_provider_id(&model.provider);
                    Model {
                        is_default: provider == active_provider && model.id == active_model,
                        id: model.id,
                        name: model.name,
                        backend: self.backend.id().into(),
                        model_provider: provider,
                        default_reasoning_effort: Some(model.default_reasoning),
                        reasoning_efforts: model.reasoning_efforts,
                    }
                })
                .collect(),
        })?)
    }

    pub(super) async fn providers(&self) -> anyhow::Result<Value> {
        let (models, active_provider, active_model, active_reasoning) = self.catalog(None).await?;
        let cfg = self.runtime.status().await;
        let backend_label = backend_name(self.backend.id());
        let mut grouped: Vec<(String, Vec<roder_api::backend::BackendModel>)> = Vec::new();
        for model in models {
            let provider_id = normalize_provider_id(&model.provider);
            if let Some((_, bucket)) = grouped.iter_mut().find(|(id, _)| id == &provider_id) {
                bucket.push(model);
            } else {
                grouped.push((provider_id, vec![model]));
            }
        }
        let providers = grouped
            .into_iter()
            .enumerate()
            .map(|(index, (provider_id, bucket))| {
                let display_name = provider_display_name(&provider_id);
                let models = bucket
                    .into_iter()
                    .map(|model| {
                        let context_window = model.context_window.or_else(|| {
                            roder_api::catalog::effective_model_context_window(
                                &provider_id,
                                &model.id,
                                cfg.model_context_window,
                            )
                        });
                        ModelDescriptor {
                            id: model.id,
                            name: model.name,
                            context_window,
                            default_reasoning: Some(model.default_reasoning),
                            supported_reasoning: model
                                .reasoning_efforts
                                .into_iter()
                                .map(|effort| ReasoningEffortDescriptor {
                                    effort,
                                    description: String::new(),
                                })
                                .collect(),
                        }
                    })
                    .collect();
                ProviderDescriptor {
                    id: provider_id.clone(),
                    name: display_name.clone(),
                    description: Some(format!("{display_name} via {backend_label} backend")),
                    auth_type: ProviderAuthType::None,
                    auth_label: None,
                    authenticated: true,
                    auth_detail: None,
                    recommended: provider_id == active_provider,
                    sort_order: index as i32,
                    capabilities: InferenceCapabilities::coding_agent_default(),
                    models,
                }
            })
            .collect();
        Ok(serde_json::to_value(ProvidersListResult {
            active_backend: self.backend.id().to_owned(),
            active_provider: active_provider.clone(),
            active_model: active_model.clone(),
            active_reasoning: active_reasoning.clone(),
            selection_mode: Some(ModelSelectionMode::manual(
                active_provider,
                active_model,
                Some(active_reasoning),
            )),
            routing_options: vec![],
            providers,
        })?)
    }

    pub(super) async fn select_model(&self, method: &str, params: Value) -> anyhow::Result<Value> {
        let (backend, provider, model, reasoning, thread_id) = if method == "providers/select" {
            let params: roder_protocol::ProviderSelectParams = serde_json::from_value(params)?;
            (
                params.backend,
                params.provider,
                params.model,
                params.reasoning,
                params.thread_id,
            )
        } else {
            let params: roder_protocol::ModelSelectParams = serde_json::from_value(params)?;
            match params.selection {
                roder_protocol::ModelSelectChoice::Manual {
                    backend,
                    provider,
                    model,
                    reasoning,
                } => (backend, provider, model, reasoning, params.thread_id),
                _ => anyhow::bail!("automatic model routing is unavailable for this backend"),
            }
        };
        let (requested_provider, requested_model) =
            parse_backend_selection(self.backend.id(), backend, Some(provider), model)?;
        let (models, current_provider, current_model, _) = self
            .catalog(
                requested_provider
                    .as_deref()
                    .zip(requested_model.as_deref()),
            )
            .await?;
        let provider = requested_provider.unwrap_or_else(|| current_provider.clone());
        let terminal_thread = if self.backend.has_terminal()
            && let Some(id) = &thread_id
        {
            Some(self.ensure_backend_connected(id).await?)
        } else {
            None
        };
        let model = match (&thread_id, requested_model) {
            (Some(_), None)
                if terminal_thread
                    .as_ref()
                    .is_some_and(|thread| thread.model_provider == provider) =>
            {
                terminal_thread.expect("checked terminal thread").model
            }
            (Some(id), None) if self.backend.id() == BACKEND_PI => {
                let handle = self
                    .threads
                    .read()
                    .await
                    .get(id)
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("unknown backend thread {id}"))?;
                let thread = handle.thread.read().await;
                if thread.model_provider == provider {
                    thread.model.clone()
                } else {
                    models
                        .iter()
                        .find(|candidate| {
                            normalize_provider_id(&candidate.provider) == provider
                                && candidate.is_default
                        })
                        .or_else(|| {
                            models.iter().find(|candidate| {
                                normalize_provider_id(&candidate.provider) == provider
                            })
                        })
                        .map(|candidate| candidate.id.clone())
                        .unwrap_or_default()
                }
            }
            (_, Some(model)) => model,
            (_, None) => {
                if provider == current_provider && !current_model.is_empty() {
                    current_model
                } else {
                    models
                        .iter()
                        .find(|candidate| {
                            normalize_provider_id(&candidate.provider) == provider
                                && candidate.is_default
                        })
                        .or_else(|| {
                            models.iter().find(|candidate| {
                                normalize_provider_id(&candidate.provider) == provider
                            })
                        })
                        .map(|candidate| candidate.id.clone())
                        .unwrap_or_default()
                }
            }
        };
        let selected = models
            .iter()
            .find(|candidate| {
                normalize_provider_id(&candidate.provider) == provider && candidate.id == model
            })
            .ok_or_else(|| {
                anyhow::anyhow!("unknown {} model {provider}/{model}", self.backend.id())
            })?;
        let reasoning = reasoning.unwrap_or_else(|| selected.default_reasoning.clone());
        anyhow::ensure!(
            !self.backend.has_terminal()
                || reasoning == selected.default_reasoning
                || selected.reasoning_efforts.contains(&reasoning),
            "Claude Code model {model} does not support effort {reasoning}",
        );
        let applied = if (self.backend.id() == BACKEND_PI || self.backend.has_terminal())
            && let Some(thread_id) = &thread_id
        {
            self.command(thread_id, |reply| {
                Command::SelectModel(provider, model, reasoning, reply)
            })
            .await?
        } else {
            let entry = SelectedBackendModel {
                provider,
                model,
                reasoning,
            };
            *self.selected_model.write().await = Some(entry.clone());
            if !self.backend.has_terminal()
                && let Some(thread_id) = thread_id
                && let Some(handle) = self.threads.read().await.get(&thread_id).cloned()
            {
                let mut thread = handle.thread.write().await;
                thread.model_provider = entry.provider.clone();
                thread.model = entry.model.clone();
                thread.selection_mode = Some(ModelSelectionMode::manual(
                    entry.provider.clone(),
                    entry.model.clone(),
                    Some(entry.reasoning.clone()),
                ));
            }
            entry
        };
        let backend_id = self.backend.id().to_owned();
        if method == "providers/select" {
            Ok(serde_json::to_value(ProviderSelectResult {
                backend: backend_id,
                provider: applied.provider,
                model: applied.model,
                reasoning: applied.reasoning,
                model_profile: None,
                model_switch_summary: None,
            })?)
        } else {
            Ok(serde_json::to_value(ModelSelectResult {
                selection_mode: ModelSelectionMode::manual(
                    applied.provider.clone(),
                    applied.model.clone(),
                    Some(applied.reasoning.clone()),
                ),
                backend: backend_id,
                provider: applied.provider,
                model: applied.model,
                reasoning: applied.reasoning,
                model_profile: None,
                model_switch_summary: None,
            })?)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use roder_api::backend::{BackendModel, BackendStart, BackendThreadSummary};
    use roder_api::extension::ExtensionRegistryBuilder;
    use roder_core::{RuntimeConfig, fake_provider::FakeInferenceEngine};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct CatalogBackend(AtomicUsize);

    #[async_trait::async_trait]
    impl AgentBackend for CatalogBackend {
        fn id(&self) -> &'static str {
            "antigravity"
        }

        async fn connect(&self, _: BackendStart) -> anyhow::Result<Box<dyn AgentBackendSession>> {
            anyhow::bail!("catalog-only test backend")
        }

        async fn list_threads(
            &self,
            _: PathBuf,
            _: Option<usize>,
        ) -> anyhow::Result<Vec<BackendThreadSummary>> {
            Ok(vec![])
        }

        async fn list_models(&self, _: PathBuf) -> anyhow::Result<Vec<BackendModel>> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(vec![
                BackendModel {
                    provider: "google".into(),
                    id: "gemini-2.5-pro".into(),
                    context_window: None,
                    name: "Gemini 2.5 Pro".into(),
                    is_default: true,
                    default_reasoning: "high".into(),
                    reasoning_efforts: vec!["low".into(), "high".into()],
                },
                BackendModel {
                    provider: "anthropic".into(),
                    id: "claude-sonnet-4-5".into(),
                    context_window: None,
                    name: "Claude Sonnet 4.5".into(),
                    is_default: false,
                    default_reasoning: "medium".into(),
                    reasoning_efforts: vec!["medium".into()],
                },
            ])
        }
    }

    fn bridge() -> AgentBackendBridge {
        bridge_with_backend(Arc::new(CatalogBackend::default()))
    }

    fn bridge_with_backend(backend: Arc<CatalogBackend>) -> AgentBackendBridge {
        let mut builder = ExtensionRegistryBuilder::new();
        builder.inference_engine(Arc::new(FakeInferenceEngine));
        let runtime = Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap();
        AgentBackendBridge::new(backend, Arc::new(runtime))
    }

    #[tokio::test]
    async fn model_selection_reuses_recent_catalog_but_refreshes_unknown_or_expired_models() {
        let backend = Arc::new(CatalogBackend::default());
        let bridge = bridge_with_backend(backend.clone());
        bridge.providers().await.unwrap();
        assert_eq!(backend.0.load(Ordering::Relaxed), 1);

        let select = |model: &'static str| {
            bridge.select_model(
                "providers/select",
                json!({ "provider": "anthropic", "model": model }),
            )
        };
        assert_eq!(
            select("claude-sonnet-4-5").await.unwrap()["model"],
            "claude-sonnet-4-5"
        );
        assert_eq!(backend.0.load(Ordering::Relaxed), 1);

        assert!(select("not-in-catalog").await.is_err());
        assert_eq!(backend.0.load(Ordering::Relaxed), 2);

        bridge.model_catalog.write().await.as_mut().unwrap().loaded =
            Instant::now() - MODEL_CATALOG_TTL;
        select("claude-sonnet-4-5").await.unwrap();
        assert_eq!(backend.0.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn backend_names_follow_the_selected_runtime() {
        assert_eq!(backend_name("codex"), "Codex");
        assert_eq!(backend_name("antigravity"), "Antigravity");
        assert_eq!(backend_name("custom"), "custom");
    }

    #[tokio::test]
    async fn backend_catalog_groups_models_by_real_provider_and_exposes_backend() {
        let bridge = bridge();
        let init = bridge.initialize().await.unwrap();
        assert_eq!(init["backend"], "antigravity");
        assert_eq!(init["provider"], "google");
        assert_eq!(init["model"], "gemini-2.5-pro");

        let providers = bridge.providers().await.unwrap();
        assert_eq!(providers["active_backend"], "antigravity");
        assert_eq!(providers["active_provider"], "google");
        assert_eq!(providers["active_model"], "gemini-2.5-pro");
        assert_eq!(providers["providers"].as_array().unwrap().len(), 2);
        assert_eq!(providers["providers"][0]["id"], "google");
        assert_eq!(providers["providers"][0]["name"], "Google");
        assert_eq!(
            providers["providers"][0]["models"][0]["id"],
            "gemini-2.5-pro"
        );
        assert_eq!(providers["providers"][1]["id"], "anthropic");
        assert_eq!(
            providers["providers"][1]["models"][0]["id"],
            "claude-sonnet-4-5"
        );

        let models = bridge.models().await.unwrap();
        assert_eq!(models["models"][0]["backend"], "antigravity");
        assert_eq!(models["models"][0]["modelProvider"], "google");
        assert_eq!(models["models"][0]["id"], "gemini-2.5-pro");
        assert_eq!(models["models"][1]["backend"], "antigravity");
        assert_eq!(models["models"][1]["modelProvider"], "anthropic");
        assert_eq!(models["models"][1]["id"], "claude-sonnet-4-5");
    }

    #[tokio::test]
    async fn backend_select_model_accepts_provider_pair_and_canonical_model_ref() {
        let bridge = bridge();
        let selected = bridge
            .select_model(
                "providers/select",
                json!({
                    "backend": "antigravity",
                    "provider": "anthropic",
                    "model": "claude-sonnet-4-5"
                }),
            )
            .await
            .unwrap();
        assert_eq!(selected["backend"], "antigravity");
        assert_eq!(selected["provider"], "anthropic");
        assert_eq!(selected["model"], "claude-sonnet-4-5");

        let selected = bridge
            .select_model(
                "model/select",
                json!({
                    "selection": {
                        "type": "manual",
                        "provider": "antigravity/google/gemini-2.5-pro"
                    }
                }),
            )
            .await
            .unwrap();
        assert_eq!(selected["backend"], "antigravity");
        assert_eq!(selected["provider"], "google");
        assert_eq!(selected["model"], "gemini-2.5-pro");

        let wrong_backend = bridge
            .select_model(
                "providers/select",
                json!({
                    "backend": "codex",
                    "provider": "google",
                    "model": "gemini-2.5-pro"
                }),
            )
            .await
            .unwrap_err();
        assert!(wrong_backend.to_string().contains("must be antigravity"));
    }

    #[tokio::test]
    async fn unavailable_backend_model_names_the_selected_backend_and_provider() {
        let error = bridge()
            .select_model(
                "providers/select",
                json!({"provider": "google", "model": "unavailable"}),
            )
            .await
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "unknown antigravity model google/unavailable"
        );
    }
}
