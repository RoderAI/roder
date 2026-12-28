use std::time::{Duration, Instant};

use super::*;
use crate::palette::sources::{ASTRA_PERSISTENT, astra_preset};
use crate::palette::{PaletteEntry, PaletteItem};

const CATALOG_TTL: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(in crate::app) struct NativeModelPicker {
    pub(in crate::app) picker: Option<&'static str>,
    pub(in crate::app) login: Option<tokio::task::JoinHandle<anyhow::Result<ProviderAuthResult>>>,
    pub(super) preview: Option<ProviderOption>,
    pub(super) effort_override: Option<usize>,
    pub(super) recent: Vec<String>,
    route: Option<(String, String)>,
    pub(in crate::app) query_selected: bool,
    pub(in crate::app) loading: bool,
    pub(in crate::app) load_failed: bool,
    catalog: Option<(Instant, Arc<ProvidersListResult>)>,
    request: Option<tokio::task::JoinHandle<anyhow::Result<ProvidersListResult>>>,
}

impl NativeModelPicker {
    pub(in crate::app) fn set_route(&mut self, mode: Option<&ModelSelectionMode>) {
        self.route = match mode {
            Some(ModelSelectionMode::Auto {
                option_id, label, ..
            }) => Some((option_id.clone(), label.clone())),
            _ => None,
        };
    }

    /// Whether a router chooses the model instead of the user.
    pub(in crate::app) fn has_route(&self) -> bool {
        self.route.is_some()
    }
}

fn option_name(option: &ProviderOption) -> &str {
    if option.model_name.is_empty() || option.model_name == option.model_id {
        roder_api::lookup_provider_model(&option.provider_id, &option.model_id)
            .map_or(&option.model_id, |model| model.display_name)
    } else {
        &option.model_name
    }
}

impl Drop for NativeModelPicker {
    fn drop(&mut self) {
        if let Some(task) = &self.login {
            task.abort();
        }
        if let Some(request) = &self.request {
            request.abort();
        }
    }
}

impl<C: AppClient> TuiApp<C> {
    pub(in crate::app) fn native_model_picker_open(&self) -> bool {
        self.show_palette && matches!(self.native_models.picker, Some("models" | "effort"))
    }

    fn start_picker(&mut self, source: &'static str) {
        self.show_provider_popup = false;
        self.show_palette = true;
        self.native_models.picker = Some(source);
        self.native_models.effort_override = None;
        self.native_models.preview = None;
        self.native_models.load_failed = false;
        self.native_models.query_selected = false;
        self.palette_query.clear();
        self.palette_source_filter = Some(source.into());
        self.palette_entries.clear();
        self.palette_state.select(None);
    }

    pub(in crate::app) fn invalidate_model_catalog(&mut self) {
        self.native_models.catalog = None;
        if let Some(task) = self.native_models.request.take() {
            task.abort();
        }
        self.native_models.loading = false;
    }

    /// Load the model list in the background. `poll_native_models` applies it.
    pub(in crate::app) fn request_model_catalog(&mut self) {
        if self.native_models.request.is_some() {
            return;
        }
        let client = self.client.clone();
        self.native_models.request =
            Some(tokio::spawn(
                async move { request_provider_list(&client).await },
            ));
        self.native_models.loading = true;
    }

    pub(super) fn open_native_model_picker(&mut self, source: &'static str) {
        self.start_picker(source);
        if let Some((loaded, list)) = &self.native_models.catalog
            && loaded.elapsed() < CATALOG_TTL
        {
            let list = Arc::clone(list);
            self.set_native_model_entries(&list);
        } else {
            self.request_model_catalog();
        }
    }

    pub(in crate::app) async fn poll_native_models(&mut self) -> bool {
        if !self
            .native_models
            .request
            .as_ref()
            .is_some_and(|request| request.is_finished())
        {
            return false;
        }
        let Some(request) = self.native_models.request.take() else {
            return false;
        };
        self.native_models.loading = false;
        let open = self.native_model_picker_open();
        match request.await.map_err(anyhow::Error::from).and_then(|r| r) {
            Ok(list) => {
                if open {
                    self.set_native_model_entries(&list);
                } else if self.show_provider_popup {
                    self.refresh_provider_popup(&list);
                }
                self.native_models.catalog = Some((Instant::now(), Arc::new(list)));
            }
            Err(error) if open => {
                self.native_models.load_failed = true;
                self.record_error(format!("Could not load models: {error}"));
            }
            Err(error) if self.show_provider_popup => {
                self.record_error(format!("providers/list failed: {error}"));
            }
            Err(_) => {}
        }
        open || self.show_provider_popup
    }

    fn set_native_model_entries(&mut self, list: &ProvidersListResult) {
        self.model_options = provider_options_from_list(list);
        self.provider_choices = provider_choices_from_list(list);
        if self.native_models.picker == Some("effort") {
            if self.native_models.route.is_none()
                && let Some(option) = self.palette_model_option(&self.provider, &self.model)
            {
                self.show_native_efforts(option.clone());
            }
            return;
        }
        self.palette_entries = model_source(list).entries();
        self.group_native_options();
        self.focus_palette_query();
    }

    pub(super) fn group_native_options(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.palette_entries.retain_mut(|entry| {
            if let PaletteAction::SwitchModel {
                provider,
                model,
                reasoning,
            } = &entry.action
            {
                let persistent = astra_preset(provider, model, reasoning.as_deref());
                if reasoning.is_some() && !persistent {
                    return false;
                }
                if !seen.insert((provider.clone(), model.clone(), persistent)) {
                    return false;
                }
                if let Some(option) = self.model_options.iter().find(|o| {
                    o.routing_option_id.is_none()
                        && o.provider_id == *provider
                        && o.model_id == *model
                }) {
                    entry.item.title = if persistent {
                        ASTRA_PERSISTENT
                    } else {
                        option_name(option)
                    }
                    .to_owned();
                    let mut subtitle = if option.provider_name.is_empty() {
                        provider.clone()
                    } else {
                        option.provider_name.clone()
                    };
                    if entry.item.title != *model {
                        subtitle.push_str(" · ");
                        subtitle.push_str(model);
                    }
                    entry.item.subtitle = Some(subtitle);
                    if !persistent {
                        entry.item.keywords.extend(
                            option
                                .reasoning_options
                                .iter()
                                .filter(|r| !astra_preset(provider, model, Some(&r.effort)))
                                .map(|r| r.effort.clone()),
                        );
                    }
                }
            }
            true
        });
    }

    pub(in crate::app) fn native_entry_active(&self, action: &PaletteAction) -> bool {
        match action {
            PaletteAction::SelectModelRoute(id) => self
                .native_models
                .route
                .as_ref()
                .is_some_and(|(current, _)| current == id),
            PaletteAction::SwitchModel {
                provider,
                model,
                reasoning,
            } => {
                self.native_models.route.is_none()
                    && provider == &self.provider
                    && model == &self.model
                    && reasoning.as_ref().map_or_else(
                        || !astra_preset(provider, model, Some(&self.reasoning_effort)),
                        |r| r == &self.reasoning_effort,
                    )
            }
            PaletteAction::SwitchThread(id) => id == &self.thread_id,
            _ => false,
        }
    }

    pub(super) fn focus_current_option(&mut self) {
        let matches = self.palette_matches();
        let selected = matches
            .iter()
            .position(|m| self.native_entry_active(&m.entry.action))
            .or_else(|| (!matches.is_empty()).then_some(0));
        self.palette_state.select(selected);
    }

    pub(super) fn native_model_active(&self, option: &ProviderOption) -> bool {
        self.native_models.route.is_none()
            && option.provider_id == self.provider
            && option.model_id == self.model
    }

    pub(super) fn native_effort_index(&self, option: &ProviderOption) -> Option<usize> {
        let current = self.native_model_active(option);
        option
            .reasoning_options
            .iter()
            .position(|r| current && r.effort == self.reasoning_effort)
            .or_else(|| {
                option
                    .reasoning_options
                    .iter()
                    .position(|r| Some(&r.effort) == option.default_reasoning.as_ref())
            })
            .or_else(|| (!option.reasoning_options.is_empty()).then_some(0))
    }

    // The plain Astra row must let users leave the Persistent preset.
    pub(super) fn model_row_effort_index(&self, option: &ProviderOption) -> Option<usize> {
        if self.native_model_active(option)
            && astra_preset(
                &option.provider_id,
                &option.model_id,
                Some(&self.reasoning_effort),
            )
        {
            return option
                .reasoning_options
                .iter()
                .position(|r| Some(&r.effort) == option.default_reasoning.as_ref())
                .or_else(|| {
                    option
                        .reasoning_options
                        .iter()
                        .position(|r| r.effort != roder_api::REASONING_PERSISTENT)
                });
        }
        self.native_effort_index(option)
    }

    pub(super) fn show_native_efforts(&mut self, option: ProviderOption) {
        self.start_picker("effort");
        let selected = self.native_effort_index(&option);
        self.palette_entries = option
            .reasoning_options
            .iter()
            .map(|r| PaletteEntry {
                source_id: "effort".into(),
                source_label: "Reasoning".into(),
                item: PaletteItem {
                    id: r.effort.clone(),
                    title: r.effort.clone(),
                    subtitle: Some(r.description.clone()),
                    keywords: vec![],
                    icon: None,
                },
                action: PaletteAction::SwitchModel {
                    provider: option.provider_id.clone(),
                    model: option.model_id.clone(),
                    reasoning: Some(r.effort.clone()),
                },
            })
            .collect();
        self.native_models.preview = Some(option);
        self.palette_state.select(selected);
    }

    pub(in crate::app) fn native_model_details(&self) -> (String, String, Vec<String>) {
        if let Some(option) = self.native_models.preview.as_ref() {
            let level = self
                .palette_state
                .selected()
                .and_then(|i| option.reasoning_options.get(i));
            return (
                option_name(option).to_owned(),
                level.map_or_else(|| self.reasoning_effort.clone(), |r| r.effort.clone()),
                option
                    .reasoning_options
                    .iter()
                    .map(|r| r.effort.clone())
                    .collect(),
            );
        }
        let label = if let Some((_, label)) = &self.native_models.route {
            label.clone()
        } else if astra_preset(&self.provider, &self.model, Some(&self.reasoning_effort)) {
            ASTRA_PERSISTENT.to_owned()
        } else {
            self.palette_model_option(&self.provider, &self.model)
                .map(option_name)
                .or_else(|| {
                    roder_api::lookup_provider_model(&self.provider, &self.model)
                        .map(|m| m.display_name)
                })
                .unwrap_or(&self.model)
                .to_owned()
        };
        (label, self.reasoning_effort.clone(), vec![])
    }
}

#[cfg(test)]
mod selection_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{test_app, test_provider_option, test_thread_with_items};

    #[tokio::test]
    async fn native_effort_preview_preserves_order_and_cancel_restores_the_current_model() {
        let mut app = test_app();
        let mut option = test_provider_option("openai", "OpenAI", "gpt-6.3-astra");
        option.default_reasoning = Some("medium".into());
        let efforts = ["none", "low", "medium", "high", "xhigh"];
        option.reasoning_options = efforts
            .iter()
            .map(|level| ReasoningEffortDescriptor {
                effort: (*level).into(),
                description: String::new(),
            })
            .collect();
        app.show_native_efforts(option.clone());
        let frame = app.native_view_state();
        assert_eq!(frame.model_label, "GPT-6.3 Astra");
        assert_eq!(frame.reasoning_options, efforts);
        assert_eq!(frame.palette.unwrap().selected, 2);
        app.close_palette();
        assert_eq!(app.native_view_state().model_label, "Mock");

        app.provider.clone_from(&option.provider_id);
        app.model.clone_from(&option.model_id);
        app.reasoning_effort = "none".into();
        app.show_native_efforts(option);
        let picker = app.native_view_state().palette.unwrap();
        assert_eq!(picker.selected, 0);
        assert_eq!(picker.checked, vec![0]);
        assert_eq!(picker.entries[0].1.id, "none");
        assert_eq!(picker.entries[4].1.id, "xhigh");
    }

    #[tokio::test]
    async fn native_astra_picker_exposes_persistent_as_a_distinct_selection() {
        let mut app = test_app();
        let mut option = test_provider_option("codex", "Codex", "gpt-6.3-astra");
        let model = roder_api::models_for_codex(false)
            .into_iter()
            .find(|model| model.id == option.model_id)
            .unwrap();
        option.reasoning_options = model.supported_reasoning;
        option.default_reasoning = model.default_reasoning;
        app.provider.clone_from(&option.provider_id);
        app.model.clone_from(&option.model_id);
        app.reasoning_effort = "persistent".into();
        app.show_native_efforts(option);
        let frame = app.native_view_state();
        let picker = frame.palette.unwrap();
        assert_eq!(frame.reasoning, "persistent");
        assert_eq!(frame.reasoning_options[picker.selected], "persistent");
        assert_eq!(picker.entries[picker.selected].1.id, "persistent");
        assert_eq!(picker.checked, vec![picker.selected]);
    }

    #[tokio::test]
    async fn native_effort_with_no_advertised_options_does_not_apply_a_model() {
        let mut app = test_app();
        let (mut host, _) = NativeSurface::new();
        app.show_native_efforts(test_provider_option("mock", "Mock", "other"));
        app.execute_selected_palette_action(Some(&mut host)).await;
        assert_eq!(app.native_view_state().composer_picker(), Some("effort"));
        assert_eq!(app.model, "mock");
    }

    #[tokio::test]
    async fn native_threads_keep_recency_and_use_metadata_without_loading_all_turns() {
        let mut app = test_app();
        let mut recent = test_thread_with_items("thread-test", vec![]);
        recent.name = Some("Zebra".into());
        recent.preview = "Fix the\n flaky test".into();
        recent.cwd = "/Users/name/roder".into();
        recent.turns = None;
        recent.message_count = Some(301);
        let mut old = test_thread_with_items("old", vec![]);
        old.name = Some("Ant".into());
        app.palette_entries = thread_source(&[recent, old]).entries();
        app.show_palette = true;
        app.palette_source_filter = Some("threads".into());
        let picker = app.native_view_state().palette.unwrap();
        assert_eq!(picker.checked, vec![0]);
        assert_eq!(picker.entries[0].1.title, "Zebra");
        assert_eq!(
            picker.entries[0].1.subtitle.as_deref(),
            Some("roder · 301 messages · Fix the flaky test")
        );
        assert_eq!(picker.entries[1].1.subtitle.as_deref(), Some("tmp"));
    }

    async fn finish_catalog(app: &mut TuiApp<roder_app_server::LocalAppClient>) {
        tokio::time::timeout(Duration::from_secs(2), async {
            while app.native_models.loading {
                app.poll_native_models().await;
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("mock provider catalog");
    }

    #[tokio::test]
    async fn provider_menu_opens_before_models_load_and_keeps_the_filter() {
        let mut app = crate::app::tests::test_app();
        app.model_options.clear();
        app.provider_choices.clear();
        app.open_provider_popup();
        assert!(app.show_provider_popup);
        assert!(!app.provider_menu_items.is_empty());
        assert!(app.native_models.loading);

        app.open_models_submenu();
        app.provider_menu_filter = "mock".into();
        finish_catalog(&mut app).await;
        assert_eq!(app.provider_menu_filter, "mock");
        assert!(
            app.filtered_provider_menu_items()
                .iter()
                .any(|item| matches!(item, ProviderMenuItem::Model(_)))
        );
        assert!(app.provider_state.selected().is_some());
    }

    #[tokio::test]
    async fn native_picker_accepts_search_while_loading_and_reopens_from_cache() {
        let mut app = crate::app::tests::test_app();
        let (mut host, _) = NativeSurface::new();
        app.handle_native_command(NativeInput::Models, &mut host)
            .await;
        let picker = app.native_view_state().palette.unwrap();
        assert_eq!(picker.picker, Some("models"));
        assert_eq!(picker.empty_message, "Loading models...");
        app.handle_palette_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE), None)
            .await;
        finish_catalog(&mut app).await;
        let picker = app.native_view_state().palette.unwrap();
        assert_eq!(picker.query, "m");
        assert!(!picker.entries.is_empty());

        app.handle_native_command(NativeInput::ClosePicker, &mut host)
            .await;
        app.handle_native_command(NativeInput::Models, &mut host)
            .await;
        let picker = app.native_view_state().palette.unwrap();
        assert!(picker.query.is_empty());
        assert!(!picker.entries.is_empty());
        assert!(!app.native_models.loading);
    }

    #[tokio::test]
    async fn completion_after_dismissal_does_not_reopen_picker() {
        let mut app = crate::app::tests::test_app();
        let (mut host, _) = NativeSurface::new();
        app.handle_native_command(NativeInput::Models, &mut host)
            .await;
        app.handle_native_command(NativeInput::ClosePicker, &mut host)
            .await;
        finish_catalog(&mut app).await;
        assert!(app.native_view_state().palette.is_none());
        assert!(app.native_models.catalog.is_some());
    }
}
