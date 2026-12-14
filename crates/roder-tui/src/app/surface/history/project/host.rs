use super::*;
use crate::NativeViewState;
use crate::app::surface::NativeThreadRefresh;
use roder_app_client::AppNotificationReceiver;
use roder_protocol::{ToolExecutionRequestedNotification, ToolsResolveResult};
use std::{collections::HashSet, path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::{broadcast::error::RecvError, watch};

pub(in crate::app::surface::history) struct Host<R> {
    pub(in crate::app::surface::history) root: Option<PathBuf>,
    frames: watch::Receiver<Option<Arc<NativeViewState>>>,
    receiver: R,
    managers: HashSet<String>,
    tick: tokio::time::Interval,
}

pub(in crate::app::surface::history) enum Event {
    Tool(Box<ToolExecutionRequestedNotification>),
    Review(String),
}

impl<R: AppNotificationReceiver> Host<R> {
    pub(in crate::app::surface::history) fn new(
        client: &impl AppClient<NotificationReceiver = R>,
        root: Option<PathBuf>,
        frames: watch::Receiver<Option<Arc<NativeViewState>>>,
    ) -> Self {
        let mut tick = tokio::time::interval(Duration::from_secs(30));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        Self {
            root,
            frames,
            receiver: client.subscribe_notifications(),
            managers: HashSet::new(),
            tick,
        }
    }

    pub(in crate::app::surface::history) fn identify(&mut self, list: &[NativeThread]) {
        self.managers = list
            .iter()
            .filter(|t| t.coordinator)
            .map(|t| t.id.clone())
            .collect();
    }

    pub(in crate::app::surface::history) async fn next(&mut self) -> Event {
        if self.root.is_none() || self.managers.is_empty() {
            return std::future::pending().await;
        }
        loop {
            tokio::select! {
                notification = self.receiver.recv() => match notification {
                    Ok(n) if n.method == "thread/toolExecutionRequested" => {
                        if let Ok(req) = serde_json::from_value::<ToolExecutionRequestedNotification>(n.params)
                            && self.managers.contains(&req.thread_id)
                            && self.frames.borrow().as_ref().is_some_and(|f| f.session_thread_id == req.thread_id)
                        { return Event::Tool(Box::new(req)); }
                    }
                    Err(RecvError::Closed) => return std::future::pending().await,
                    _ => {}
                },
                _ = self.tick.tick() => {
                    if let Some(f) = self.frames.borrow().as_ref()
                        && self.managers.contains(&f.session_thread_id)
                        && !f.working && f.attention.is_none() && f.queued.is_empty() && f.composer.is_empty() {
                        return Event::Review(f.session_thread_id.clone());
                    }
                }
            }
        }
    }

    pub(in crate::app::surface::history) async fn handle(
        &mut self,
        event: Event,
        client: &impl AppClient,
        refresh: &NativeThreadRefresh,
    ) -> Result<()> {
        let root = self.root.as_deref().context("Missing project")?;
        match event {
            Event::Tool(req) => {
                let result = match Store::open(root).and_then(|s| s.claim(&req.request_id)) {
                    Ok(false) => return Ok(()),
                    Ok(true) => execute(client, root, &req.call.name, req.call.arguments).await,
                    Err(e) => Err(e),
                };
                let (output, error) = match result {
                    Ok(v) => (v.to_string(), false),
                    Err(e) => (e.to_string(), true),
                };
                let resolved: ToolsResolveResult = thread_request(
                    client,
                    "tools/resolve",
                    json!({
                        "requestId":req.request_id,"turnId":req.turn_id,"executor":req.executor,
                        "output":output,"isError":error
                    }),
                )
                .await?;
                ensure!(resolved.resolved, "Tool request expired");
                refresh.request();
            }
            Event::Review(id) => {
                if refresh.project_reviews() == 0 {
                    return Ok(());
                }
                let watched = Store::open(root)?.pending()?;
                if watched.is_empty() {
                    return Ok(());
                }
                let list =
                    threads_list(client, Some(root.to_str().context("Invalid folder")?)).await?;
                if !list.iter().any(|t| {
                    t.id == id
                        && is_manager(t)
                        && t.status.active_turn_id.is_none()
                        && t.status.active_flags.is_empty()
                }) {
                    return Ok(());
                }
                let ready: Vec<_> = list
                    .iter()
                    .filter(|t| {
                        watched.contains(&t.id)
                            && !is_manager(t)
                            && t.runner.is_none()
                            && t.external_tools.is_empty()
                            && (t.status.active_turn_id.is_none()
                                || t.status.active_flags.iter().any(|flag| {
                                    matches!(
                                        flag.as_str(),
                                        "approvalRequired"
                                            | "userInputRequired"
                                            | "planExitRequired"
                                    )
                                }))
                    })
                    .map(|t| t.id.clone())
                    .collect();
                if ready.is_empty() {
                    return Ok(());
                }
                use std::sync::atomic::Ordering::Relaxed;
                if refresh
                    .reviews
                    .try_update(Relaxed, Relaxed, |n| n.checked_sub(1))
                    .is_err()
                {
                    return Ok(());
                }
                let prompt = format!(
                    "Automatic review, not new authorization. Inspect these workers, reconcile issues and report verified changes or blockers: {}",
                    ready.join(", ")
                );
                start(client, &id, &prompt).await?;
                for thread in ready {
                    Store::open(root)?.track(&thread, "reviewed")?;
                }
            }
        }
        Ok(())
    }
}
