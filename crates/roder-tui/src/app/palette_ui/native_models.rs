use std::time::{Duration, Instant};

use super::*;

const CATALOG_TTL: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(in crate::app) struct NativeModelPicker {
    pub(super) active: bool,
    pub(in crate::app) loading: bool,
    pub(in crate::app) load_failed: bool,
    catalog: Option<(Instant, Arc<ProvidersListResult>)>,
    request: Option<tokio::task::JoinHandle<anyhow::Result<ProvidersListResult>>>,
}

impl Drop for NativeModelPicker {
    fn drop(&mut self) {
        if let Some(request) = &self.request {
            request.abort();
        }
    }
}

impl<C: AppClient> TuiApp<C> {
    pub(in crate::app) fn native_model_picker_open(&self) -> bool {
        self.show_palette && self.native_models.active
    }

    pub(super) fn open_native_model_picker(&mut self) {
        self.show_provider_popup = false;
        self.show_palette = true;
        self.native_models.active = true;
        self.native_models.load_failed = false;
        self.palette_query.clear();
        self.palette_source_filter = Some("models".into());
        self.palette_entries.clear();
        self.palette_state.select(None);
        if let Some((loaded, list)) = &self.native_models.catalog
            && loaded.elapsed() < CATALOG_TTL
        {
            let list = Arc::clone(list);
            self.set_native_model_entries(&list);
        } else if self.native_models.request.is_none() {
            let client = self.client.clone();
            self.native_models.request =
                Some(tokio::spawn(
                    async move { request_provider_list(&client).await },
                ));
            self.native_models.loading = true;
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
                }
                self.native_models.catalog = Some((Instant::now(), Arc::new(list)));
            }
            Err(error) if open => {
                self.native_models.load_failed = true;
                self.record_error(format!("Could not load models: {error}"));
            }
            Err(_) => {}
        }
        open
    }

    fn set_native_model_entries(&mut self, list: &ProvidersListResult) {
        self.palette_entries = collect_entries(&[model_source(list)]);
        self.model_options = provider_options_from_list(list);
        self.provider_choices = provider_choices_from_list(list);
        self.clamp_palette_selection();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    async fn native_picker_accepts_search_while_loading_and_reopens_from_cache() {
        let mut app = crate::app::tests::test_app();
        let (mut host, _) = NativeSurface::new();
        app.handle_native_command(NativeInput::Models, &mut host)
            .await;
        let picker = app.native_view_state().palette.unwrap();
        assert!(picker.models_only);
        assert_eq!(picker.empty_message, "Loading models...");
        app.handle_palette_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE), None)
            .await;
        finish_catalog(&mut app).await;
        let picker = app.native_view_state().palette.unwrap();
        assert_eq!(picker.query, "m");
        assert!(!picker.entries.is_empty());

        app.handle_native_command(NativeInput::CloseModels, &mut host)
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
        app.handle_native_command(NativeInput::CloseModels, &mut host)
            .await;
        finish_catalog(&mut app).await;
        assert!(app.native_view_state().palette.is_none());
        assert!(app.native_models.catalog.is_some());
    }
}
