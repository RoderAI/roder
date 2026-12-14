//! Follow-up prompts belong to the daemon even when all windows are closed.
use anyhow::{Context, Result};
use roder_app_server::AppServer;
use roder_protocol::{JsonRpcRequest, ThreadReadResult};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, Notify};

mod store;
use store::Store;
#[cfg(test)]
mod tests;

// Neither turn/start nor turn/steer accepts an idempotency key. Persist this
// before handing a prompt over. If the daemon dies before recording the reply,
// the next daemon must leave it visible for review instead of sending it twice.
const INTERRUPTED: &str = "Delivery interrupted — check the thread before resending";

struct State {
    store: Store,
    delivered: VecDeque<Delivery>,
    edits: HashMap<String, Edit>,
}

struct Delivery {
    thread: String,
    turn: String,
    display: String,
    images: Vec<String>,
}

fn embedded_images(input: &Value) -> impl Iterator<Item = &str> {
    input
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| part["type"] == "image")
        .filter_map(|part| part["imageUrl"].as_str())
        .filter(|url| url.starts_with("data:image/"))
}

// Only the original prompt is durable until Save succeeds. A window renews
// its reservation on each poll. A disconnect cannot stall the queue forever.
const EDIT_TIMEOUT: Duration = Duration::from_secs(60);

struct Edit {
    id: i64,
    token: String,
    until: Instant,
}

impl State {
    fn record_delivery(&mut self, thread: &str, turn: &str, entry: store::Entry) {
        self.delivered.push_back(Delivery {
            thread: thread.into(),
            turn: turn.into(),
            display: entry.display,
            images: embedded_images(&entry.input).map(str::to_owned).collect(),
        });
        if self.delivered.len() > 256 {
            self.delivered.pop_front();
        }
        // Multiple windows can read a receipt. Bound retained image data
        // independently of the small text receipts, newest deliveries first.
        let mut remaining = 32 * 1024 * 1024;
        for delivery in self.delivered.iter_mut().rev() {
            let bytes = delivery.images.iter().map(String::len).sum::<usize>();
            if bytes > remaining {
                delivery.images.clear();
            } else {
                remaining -= bytes;
            }
        }
    }

    fn editing(&mut self, thread: &str) -> Option<&mut Edit> {
        if self
            .edits
            .get(thread)
            .is_some_and(|edit| edit.until <= Instant::now())
        {
            self.edits.remove(thread);
        }
        self.edits.get_mut(thread)
    }
}

pub(super) struct Queue {
    state: Mutex<State>,
    changed: Notify,
    server: Arc<AppServer>,
}
impl Queue {
    pub async fn is_empty(&self) -> bool {
        // Never allow a managed restart on a failed queue read.
        self.state.lock().await.store.is_empty().unwrap_or(false)
    }

    pub fn open(server: Arc<AppServer>, path: &Path) -> Result<Self> {
        Ok(Self {
            state: Mutex::new(State {
                store: Store::open(path)?,
                delivered: VecDeque::new(),
                edits: HashMap::new(),
            }),
            changed: Notify::new(),
            server,
        })
    }

    pub async fn run(&self, resume_backend: bool) -> Result<()> {
        let mut recovered = if resume_backend {
            self.state.lock().await.store.threads()?
        } else {
            HashSet::new()
        };
        loop {
            let next = self.changed.notified();
            let threads = self.state.lock().await.store.ready_threads();
            match threads {
                Ok(threads) if threads.is_empty() => {
                    next.await;
                    continue;
                }
                Ok(threads) => {
                    for thread in threads {
                        if let Err(err) = self.dispatch(&thread, &mut recovered).await {
                            eprintln!("Could not dispatch Flash follow-up: {err}");
                        }
                    }
                }
                Err(err) => eprintln!("Could not read Flash queue: {err}"),
            }
            tokio::select! {_=next=>{},_=tokio::time::sleep(Duration::from_millis(200))=>{}}
        }
    }

    async fn rpc(&self, method: &str, params: Value) -> Result<Value> {
        let res = self
            .server
            .handle_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(1.into()),
                method: method.into(),
                params: Some(params),
            })
            .await;
        if let Some(err) = res.error {
            anyhow::bail!("{}", err.message);
        }
        res.result.context("App-server returned an empty result")
    }

    async fn idle(&self, thread: &str, recovered: &mut HashSet<String>) -> Result<bool> {
        // Lifecycle backends can read history without a live session. Reconnect
        // their saved handle once before trying to start the next turn.
        if recovered.contains(thread) {
            self.rpc("thread/resume", json!({"threadId":thread,"limit":1}))
                .await?;
            recovered.remove(thread);
        }
        let result = self
            .rpc(
                "thread/read",
                json!({"threadId":thread,"includeTurns":false}),
            )
            .await?;
        let status = serde_json::from_value::<ThreadReadResult>(result)?
            .thread
            .context("Thread unavailable")?
            .status;
        Ok(status.active_turn_id.is_none() && status.kind == "idle")
    }

    async fn dispatch(&self, thread: &str, recovered: &mut HashSet<String>) -> Result<()> {
        if self.state.lock().await.editing(thread).is_some() {
            return Ok(());
        }
        let idle = self.idle(thread, recovered).await;
        if matches!(idle, Ok(false)) {
            return Ok(());
        }
        // Keep mutation and admission ordered. An edit racing admission either
        // claims the queued entry or receives the explicit already-started error.
        let mut state = self.state.lock().await;
        if state.editing(thread).is_some() {
            return Ok(());
        }
        let Some(entry) = state.store.head(thread)?.filter(|e| e.error.is_none()) else {
            return Ok(());
        };
        let result = match idle {
            Ok(_) => {
                state.store.set_error(thread, entry.id, Some(INTERRUPTED))?;
                self.rpc("turn/start", json!({"threadId":thread,"input":entry.input}))
                    .await
            }
            Err(err) => Err(err),
        };
        match result {
            Ok(receipt) => {
                state.store.remove(thread, entry.id)?;
                if let Some(turn) = receipt["turnId"].as_str() {
                    state.record_delivery(thread, turn, entry);
                }
            }
            Err(err) => {
                state
                    .store
                    .set_error(thread, entry.id, Some(&err.to_string()))?;
            }
        }
        Ok(())
    }

    pub async fn request(&self, params: Value) -> Result<Value> {
        let thread = params["threadId"].as_str().context("Missing threadId")?;
        let mut state = self.state.lock().await;
        if matches!(
            params["action"].as_str(),
            Some("edit" | "move" | "steer" | "take")
        ) {
            anyhow::ensure!(
                state.editing(thread).is_none(),
                "This queue is being edited in another window"
            );
        }
        match params["action"].as_str() {
            Some("edit") => {
                let id = params["id"].as_i64().context("Missing queue ID")?;
                let item = state.store.prompt(thread, id)?;
                let token = state.store.edit_token()?;
                state.edits.insert(
                    thread.to_owned(),
                    Edit {
                        id,
                        token: token.clone(),
                        until: Instant::now() + EDIT_TIMEOUT,
                    },
                );
                return Ok(json!([token, item.input]));
            }
            Some("saveEdit" | "cancelEdit") => {
                let id = params["id"].as_i64().context("Missing queue ID")?;
                let token = params["token"].as_str().context("Missing edit token")?;
                let owned = state
                    .editing(thread)
                    .is_some_and(|edit| edit.id == id && edit.token == token);
                if params["action"] == "saveEdit" {
                    anyhow::ensure!(
                        owned,
                        "Edit expired. Check the queue and conversation before resending."
                    );
                    let input = params["input"]
                        .as_array()
                        .filter(|v| !v.is_empty())
                        .context("Missing input")?;
                    let display = params["display"].as_str().context("Missing display")?;
                    state.store.replace(thread, id, display, input)?;
                }
                if owned {
                    state.edits.remove(thread);
                    self.changed.notify_one();
                }
            }
            Some("delivered") => {
                let turn = params["turnId"].as_str().context("Missing turnId")?;
                return Ok(json!(
                    state
                        .delivered
                        .iter()
                        .rev()
                        .find(|d| d.thread == thread && d.turn == turn)
                        .map(|d| (&d.display, &d.images))
                ));
            }
            Some("add") => {
                let input = params["input"]
                    .as_array()
                    .filter(|v| !v.is_empty())
                    .context("Missing input")?;
                let display = params["display"].as_str().context("Missing display")?;
                state.store.add(thread, display, input)?;
                self.changed.notify_one();
            }
            Some("previews") => {
                // Never include a local path or remote URL. This is a separate
                // request so polling the queue doesn't resend image payloads.
                let ids: HashSet<i64> = serde_json::from_value(params["ids"].clone())?;
                let mut previews = Vec::new();
                for (id, _) in state.store.rows(thread)? {
                    if ids.contains(&id) {
                        let input = state.store.prompt(thread, id)?.input;
                        if let Some(url) = embedded_images(&input).next() {
                            previews.push((id, url.to_owned()));
                        }
                    }
                }
                return Ok(json!(previews));
            }
            Some("move") => {
                let id = params["id"].as_i64().context("Missing queue ID")?;
                let target = params["targetId"].as_i64().context("Missing targetId")?;
                let after = params["after"].as_bool().context("Missing after")?;
                state.store.move_prompt(thread, id, target, after)?;
                self.changed.notify_one();
            }
            Some("take") | Some("steer") => {
                let id = params["id"].as_i64().context("Missing queue ID")?;
                let item = state.store.prompt(thread, id)?;
                if params["action"] == "steer" {
                    let turn = params["turnId"]
                        .as_str()
                        .context("Steering requires an active turn")?;
                    state.store.set_error(thread, id, Some(INTERRUPTED))?;
                    // An error does not prove the steer was never admitted.
                    // Retain the marker so dispatch can't replay it as a new turn.
                    self.rpc(
                        "turn/steer",
                        json!({"threadId":thread,"expectedTurnId":turn,"input":item.input}),
                    )
                    .await?;
                }
                state.store.remove(thread, id)?;
                self.changed.notify_one();
                return Ok(item.input);
            }
            Some("list") => {
                if let Some(token) = params["token"].as_str() {
                    let edit = state
                        .editing(thread)
                        .filter(|edit| edit.token == token)
                        .context(
                            "Edit expired. Check the queue and conversation before resending.",
                        )?;
                    edit.until = Instant::now() + EDIT_TIMEOUT;
                }
            }
            _ => anyhow::bail!("Unknown queue action"),
        }
        Ok(json!(state.store.rows(thread)?))
    }
}
