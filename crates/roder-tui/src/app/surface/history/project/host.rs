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
    expedited: bool,
}

pub(in crate::app::surface::history) enum Event {
    Refresh,
    Tool(Box<ToolExecutionRequestedNotification>),
    Review(String),
}

impl<R: AppNotificationReceiver> Host<R> {
    pub(in crate::app::surface::history) fn new(
        client: &impl AppClient<NotificationReceiver = R>,
        root: Option<PathBuf>,
        frames: watch::Receiver<Option<Arc<NativeViewState>>>,
    ) -> Self {
        let mut tick = tokio::time::interval(Duration::from_secs(60));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        Self {
            root,
            frames,
            receiver: client.subscribe_notifications(),
            managers: HashSet::new(),
            tick,
            expedited: false,
        }
    }

    pub(in crate::app::surface::history) fn identify(&mut self, list: &[NativeThread]) {
        self.managers = list
            .iter()
            .filter(|t| t.coordinator)
            .map(|t| t.id.clone())
            .collect();
    }

    pub(in crate::app::surface::history) fn check_soon(&mut self) {
        self.expedited = true;
        self.tick.reset_after(Duration::from_secs(2));
    }

    pub(in crate::app::surface::history) async fn next(&mut self) -> Event {
        if self.root.is_none() || self.managers.is_empty() {
            return std::future::pending().await;
        }
        loop {
            tokio::select! {
                notification = self.receiver.recv() => match notification {
                    // Let a burst of completions settle before reading live status.
                    Ok(n) if matches!(n.method.as_str(),"turn/completed" | "thread/status/changed") => {
                        if self.frames.borrow().as_ref().is_some_and(|f| self.managers.contains(&f.session_thread_id)) {
                            if !self.expedited {
                                self.check_soon();
                            }
                            return Event::Refresh;
                        }
                    }
                    Ok(n) if n.method == "thread/toolExecutionRequested" => {
                        if let Ok(req) = serde_json::from_value::<ToolExecutionRequestedNotification>(n.params)
                            && self.managers.contains(&req.thread_id)
                            && self.frames.borrow().as_ref().is_some_and(|f| f.session_thread_id == req.thread_id)
                        { return Event::Tool(Box::new(req)); }
                    }
                    Err(RecvError::Closed) => return std::future::pending().await,
                    Err(RecvError::Lagged(_)) => return Event::Refresh,
                    _ => {}
                },
                _ = self.tick.tick() => {
                    self.expedited = false;
                    if let Some(f) = self.frames.borrow().as_ref()
                        && self.managers.contains(&f.session_thread_id)
                        && idle(f) {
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
            Event::Refresh => refresh.request(),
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
                let mut store = Store::open(root)?;
                if store.review_limit()? <= store.reviews_used()? {
                    return Ok(());
                }
                let watched = store.pending()?;
                let mut checks = if store.persistent()? {
                    store.checkpoints()?
                } else {
                    Vec::new()
                };
                let now = time::OffsetDateTime::now_utc().unix_timestamp();
                if watched.is_empty() && checks.iter().all(|c| c.next_check > now) {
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
                // Do not interrupt a user who started typing during thread/list.
                if self
                    .frames
                    .borrow()
                    .as_ref()
                    .is_some_and(|f| f.session_thread_id != id || !idle(f))
                {
                    return Ok(());
                }
                let (events, ready): (Vec<_>, Vec<_>) = list
                    .iter()
                    .filter_map(|t| {
                        let &(activity, notified) = watched.get(&t.id)?;
                        let phase = review_phase(t, notified)?;
                        Some(((activity, phase), json!({"thread":t.id,"state":phase})))
                    })
                    .take(12)
                    .unzip();
                checks.retain(|check| {
                    let Some(thread) = &check.thread else {
                        return check.next_check <= now;
                    };
                    if ready
                        .iter()
                        .any(|update| update["thread"] == thread.as_str())
                    {
                        return true;
                    }
                    check.next_check <= now
                        && list
                            .iter()
                            .find(|t| t.id == *thread)
                            .is_none_or(|t| t.status.active_turn_id.is_none())
                });
                checks.truncate(12);
                let Some(review) = store.reserve(&events, &checks)? else {
                    return Ok(());
                };
                let context = format!("{AUTONOMY}\n\n{}", include_str!("persistent.txt"));
                let prompt = format!(
                    "Automatic project review. Worker updates: {}. Active issue checkpoints (Unix seconds): {}.",
                    Value::Array(ready),
                    json!(checks)
                );
                let params = json!({
                    "threadId":id,
                    "prompt":prompt,
                    "policyMode":"bypass",
                    "developerContext":context
                });
                let result: Result<Value> = thread_request(client, "turn/start", params).await;
                if let Err(error) = result {
                    store.retry_review(review)?;
                    return Err(error);
                }
                refresh.request();
            }
        }
        Ok(())
    }
}

fn idle(f: &NativeViewState) -> bool {
    !f.working
        && !f.model_switch_pending
        && f.palette.is_none()
        && f.panel.is_none()
        && f.attention.is_none()
        && f.queued.is_empty()
        && f.composer.is_empty()
        && f.attachments.is_empty()
}

pub(super) fn review_phase(t: &Thread, notified: bool) -> Option<&'static str> {
    if is_manager(t) || t.runner.is_some() || !t.external_tools.is_empty() {
        return None;
    }
    if t.status
        .active_flags
        .iter()
        .any(|flag| matches!(flag.as_str(), "approvalRequired" | "userInputRequired"))
    {
        return (!notified).then_some("attention");
    }
    t.status.active_turn_id.is_none().then_some("finished")
}
