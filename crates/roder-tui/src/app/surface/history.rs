//! Project history lives outside the high-frequency transcript frame. Listing
//! and managing saved threads never opens a picker or changes the active composer.
mod actions;
mod automations;
pub(in crate::app) mod project;
pub use actions::{NativeThreadAction, NativeThreadOutcome};
pub use automations::{NativeAutomation, NativeAutomationChange};

use roder_app_client::AppNotificationReceiver;
use std::sync::Arc;

use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;

use super::{NativeAttention, NativeSurface};
use crate::app::{AppClient, TuiApp, thread_resume::threads_list};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeThread {
    pub checkout: Option<std::path::PathBuf>,
    pub coordinator: bool,
    pub id: String,
    pub title: String,
    pub backend: String,
    /// Unix seconds, matching thread/list.
    pub updated_at: i64,
    pub working: bool,
    pub attention: Option<NativeAttention>,
    /// Schedules that wake this thread, including paused ones.
    pub automations: Vec<NativeAutomation>,
}

/// None until the first refresh finishes on this backend.
pub type NativeThreadHistory = Option<Result<Arc<[NativeThread]>, String>>;

#[derive(Clone, Default)]
pub struct NativeThreadRefresh {
    project_changed: Arc<Notify>,
    pending: Arc<Notify>,
    actions: actions::Port,
}

impl NativeThreadRefresh {
    pub fn project_changed(&self) {
        self.project_changed.notify_one();
    }

    /// Coalesce repeated refresh clicks, including requests before attachment.
    pub fn request(&self) {
        self.pending.notify_one();
    }
}

pub(super) struct ThreadHistory {
    refresh: NativeThreadRefresh,
    results: watch::Sender<NativeThreadHistory>,
}

impl Default for ThreadHistory {
    fn default() -> Self {
        Self {
            refresh: NativeThreadRefresh::default(),
            results: watch::Sender::new(None),
        }
    }
}

impl NativeSurface {
    /// Subscribe before attaching the surface to its app server.
    pub fn thread_history(&self) -> (NativeThreadRefresh, watch::Receiver<NativeThreadHistory>) {
        (
            self.history.refresh.clone(),
            self.history.results.subscribe(),
        )
    }

    pub(super) fn serve_thread_history<C: AppClient>(
        &self,
        app: &TuiApp<C>,
    ) -> Option<JoinHandle<()>> {
        let results = self.history.results.clone();
        if results.receiver_count() == 0 {
            return None;
        }
        let refresh = self.history.refresh.clone();
        // A backend switch reuses the native surface with a different client.
        if results.borrow().is_some() {
            results.send_replace(None);
        }
        // The previous worker may have consumed the only pre-attach permit
        // and been aborted before publishing a result. Notify coalesces any
        // permit still pending for this client.
        refresh.request();
        let client = app.client.clone();
        let project = app.project_cwd().map(str::to_owned);
        let backend = app.agent_backend.id();
        let mut actions = refresh.attach_actions();
        let local = self
            .local_project()
            .filter(|root| backend == "roder" && root.to_str() == project.as_deref())
            .map(ToOwned::to_owned);
        let frames = self.frames.subscribe();
        let input = self.input_sender.clone();
        let mut titles = client.subscribe_notifications();
        let mut listen = backend == "roder";
        Some(tokio::spawn(async move {
            let mut coordinator = project::Host::new(&client, local, frames);
            let mut automated = std::collections::HashSet::new();
            loop {
                tokio::select! {
                    _ = results.closed() => break,
                    notification = titles.recv(), if listen => {
                        match notification {
                            Ok(n) if n.method == "thread/name/updated" => {
                                if let Ok(update) = serde_json::from_value::<roder_protocol::ThreadRenameResult>(n.params)
                                    && let Some(sender) = input.upgrade()
                                {
                                    let _ = sender.send(super::NativeInput::ThreadRenamed {
                                        backend: backend.into(),
                                        thread: update.thread_id,
                                        title: update.name,
                                    });
                                    refresh.request();
                                }
                            }
                            Ok(n) if automations::affects(&n, &automated) => refresh.request(),
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => listen = false,
                            _ => {}
                        }
                        continue;
                    }
                    _ = refresh.project_changed.notified() => {
                        coordinator.check_soon();
                        continue;
                    }
                    event = coordinator.next() => {
                        if let Err(error) = coordinator.handle(event, &client, &refresh).await {
                            eprintln!("Project coordinator: {error}");
                        }
                        continue;
                    },
                    Some(action) = actions.recv() => {
                        action.run(&client, backend, coordinator.root.as_deref()).await;
                        continue;
                    }
                    _ = refresh.pending.notified() => {}
                }
                let list = load(&client, project.as_deref(), backend).await;
                if let Ok(threads) = &list {
                    coordinator.identify(threads);
                    automated = automations::threads(threads);
                }
                if results
                    .send(Some(list.map_err(|err| err.to_string())))
                    .is_err()
                {
                    break;
                }
            }
        }))
    }
}

async fn load(
    client: &impl AppClient,
    project: Option<&str>,
    backend: &str,
) -> anyhow::Result<Arc<[NativeThread]>> {
    let cwd = project.ok_or_else(|| anyhow::anyhow!("No active project"))?;
    let threads = threads_list(client, Some(cwd)).await?;
    let mut automations = automations::load(client, backend).await;
    Ok(threads
        .into_iter()
        .map(|thread| NativeThread {
            automations: automations.remove(&thread.id).unwrap_or_default(),
            ..summary(thread, backend)
        })
        .collect())
}

fn summary(thread: roder_protocol::Thread, backend: &str) -> NativeThread {
    let checkout = super::checkout(&thread);
    let coordinator = project::is_manager(&thread);
    let title = thread
        .name
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(thread.preview);
    let flags = &thread.status.active_flags;
    let attention = if flags.iter().any(|flag| flag == "userInputRequired") {
        Some(NativeAttention::Question)
    } else if flags.iter().any(|flag| flag == "approvalRequired") {
        Some(NativeAttention::Approval)
    } else {
        None
    };
    NativeThread {
        checkout,
        coordinator,
        id: thread.id,
        title: title.split_whitespace().collect::<Vec<_>>().join(" "),
        backend: backend.to_owned(),
        updated_at: thread.updated_at,
        working: thread.status.active_turn_id.is_some(),
        attention,
        automations: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{
        state::ProjectRoot,
        tests::{test_app, test_thread_with_items},
    };
    use std::time::Duration;

    #[test]
    fn preserves_identity_and_live_status_without_turns() {
        let mut thread = test_thread_with_items("thread-7", vec![]);
        thread.turns = None;
        thread.name = Some("  ".into());
        thread.preview = "First\n  message".into();
        thread.cwd = std::env::temp_dir().display().to_string();
        thread.updated_at = 123;
        thread.status.active_turn_id = Some("active".into());
        thread.status.active_flags = vec!["approvalRequired".into()];
        assert_eq!(
            summary(thread, "pi"),
            NativeThread {
                checkout: Some(std::env::temp_dir()),
                coordinator: false,
                id: "thread-7".into(),
                title: "First message".into(),
                backend: "pi".into(),
                updated_at: 123,
                working: true,
                attention: Some(NativeAttention::Approval),
                automations: vec![],
            }
        );
    }

    #[test]
    fn history_only_flags_actionable_requests_and_prioritizes_the_question_panel() {
        let mut thread = test_thread_with_items("thread-8", vec![]);
        thread.status.active_turn_id = Some("active".into());
        thread.status.active_flags = vec!["externalToolPending".into(), "interrupting".into()];
        assert_eq!(summary(thread.clone(), "roder").attention, None);
        thread.status.active_flags.push("approvalRequired".into());
        assert_eq!(
            summary(thread.clone(), "roder").attention,
            Some(NativeAttention::Approval)
        );
        thread.status.active_flags.push("userInputRequired".into());
        assert_eq!(
            summary(thread, "roder").attention,
            Some(NativeAttention::Question)
        );
    }

    #[tokio::test]
    async fn replacement_worker_refreshes_after_an_aborted_first_load() {
        let mut app = test_app();
        app.project = ProjectRoot::Local("/project".into());
        let (surface, _port) = NativeSurface::new();
        let (refresh, mut history) = surface.thread_history();
        refresh.request();
        // Simulate the old backend consuming its notification before cancellation.
        refresh.pending.notified().await;
        let worker = surface.serve_thread_history(&app).unwrap();
        tokio::time::timeout(Duration::from_secs(2), history.changed())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(&*history.borrow(), Some(Ok(_))));
        drop(history);
        worker.await.unwrap();
    }

    #[tokio::test]
    async fn pre_attach_refresh_reports_completion_and_can_be_repeated() {
        let mut app = test_app();
        app.project = ProjectRoot::Local("/project".into());
        let (surface, _port) = NativeSurface::new();
        let (refresh, mut history) = surface.thread_history();
        assert!(history.borrow().is_none());
        refresh.request();
        let worker = surface.serve_thread_history(&app).unwrap();
        for i in 0..2 {
            if i == 1 {
                refresh.request();
            }
            tokio::time::timeout(Duration::from_secs(2), history.changed())
                .await
                .unwrap()
                .unwrap();
            assert!(
                history
                    .borrow()
                    .as_ref()
                    .unwrap()
                    .as_ref()
                    .unwrap()
                    .is_empty()
            );
        }
        drop(history);
        tokio::time::timeout(Duration::from_secs(2), worker)
            .await
            .unwrap()
            .unwrap();
    }
}
