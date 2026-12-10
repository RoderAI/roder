//! Follow-up prompts belong to the daemon even when all windows are closed.
use anyhow::{Context, Result};
use roder_app_server::AppServer;
use roder_protocol::{JsonRpcRequest, ThreadReadResult};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::Duration,
};
use tokio::sync::{Mutex, Notify};

#[derive(Clone)]
struct Entry {
    id: u64,
    display: String,
    input: Value,
    error: Option<String>,
}
#[derive(Default)]
struct State {
    next: u64,
    delivered: VecDeque<(String, String, String)>,
    threads: HashMap<String, VecDeque<Entry>>,
}
pub(super) struct Queue {
    state: Mutex<State>,
    changed: Notify,
    server: Arc<AppServer>,
}
impl Queue {
    pub async fn is_empty(&self) -> bool {
        self.state
            .lock()
            .await
            .threads
            .values()
            .all(VecDeque::is_empty)
    }

    pub fn new(server: Arc<AppServer>) -> Arc<Self> {
        let queue = Arc::new(Self {
            state: Mutex::default(),
            changed: Notify::new(),
            server,
        });
        let worker = queue.clone();
        tokio::spawn(async move {
            loop {
                let next = worker.changed.notified();
                let threads: Vec<_> = worker
                    .state
                    .lock()
                    .await
                    .threads
                    .iter()
                    .filter(|(_, q)| q.front().is_some_and(|e| e.error.is_none()))
                    .map(|(id, _)| id.clone())
                    .collect();
                if threads.is_empty() {
                    next.await;
                    continue;
                }
                for thread in threads {
                    worker.dispatch(&thread).await;
                }
                tokio::select! {_=next=>{},_=tokio::time::sleep(Duration::from_millis(200))=>{}}
            }
        });
        queue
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
    async fn dispatch(&self, thread: &str) {
        let status = self
            .rpc(
                "thread/read",
                json!({"threadId":thread,"includeTurns":false}),
            )
            .await
            .and_then(|v| {
                Ok(serde_json::from_value::<ThreadReadResult>(v)?
                    .thread
                    .context("Thread unavailable")?
                    .status)
            });
        if status
            .as_ref()
            .is_ok_and(|s| s.active_turn_id.is_some() || s.kind != "idle")
        {
            return;
        }
        // Keep mutation and admission ordered. An edit racing admission either
        // claims the queued entry or receives the explicit already-started error.
        let mut state = self.state.lock().await;
        let Some(q) = state.threads.get_mut(thread) else {
            return;
        };
        let Some(entry) = q.front_mut().filter(|e| e.error.is_none()) else {
            return;
        };
        let result = match status {
            Ok(_) => {
                self.rpc("turn/start", json!({"threadId":thread,"input":entry.input}))
                    .await
            }
            Err(err) => Err(err),
        };
        match result {
            Ok(receipt) => {
                let display = entry.display.clone();
                q.pop_front();
                if q.is_empty() {
                    state.threads.remove(thread);
                }
                if let Some(turn) = receipt["turnId"].as_str() {
                    state
                        .delivered
                        .push_back((thread.into(), turn.into(), display));
                    if state.delivered.len() > 256 {
                        state.delivered.pop_front();
                    }
                }
            }
            Err(err) => {
                entry.error = Some(err.to_string());
            }
        }
    }
    pub async fn request(&self, params: Value) -> Result<Value> {
        let thread = params["threadId"].as_str().context("Missing threadId")?;
        let mut state = self.state.lock().await;
        match params["action"].as_str() {
            Some("delivered") => {
                let turn = params["turnId"].as_str().context("Missing turnId")?;
                return Ok(json!(
                    state
                        .delivered
                        .iter()
                        .rev()
                        .find(|(t, id, _)| t == thread && id == turn)
                        .map(|(_, _, display)| display)
                ));
            }
            Some("add") => {
                let input = params["input"]
                    .as_array()
                    .filter(|v| !v.is_empty())
                    .context("Missing input")?;
                let display = params["display"].as_str().context("Missing display")?;
                state.next += 1;
                let id = state.next;
                state
                    .threads
                    .entry(thread.into())
                    .or_default()
                    .push_back(Entry {
                        id,
                        display: display.into(),
                        input: json!(input),
                        error: None,
                    });
                self.changed.notify_one();
            }
            Some("take") | Some("steer") => {
                let id = params["id"].as_u64().context("Missing queue ID")?;
                let q = state
                    .threads
                    .get_mut(thread)
                    .context("Prompt already dispatched or removed")?;
                let index = q
                    .iter()
                    .position(|e| e.id == id)
                    .context("Prompt already dispatched or removed")?;
                if params["action"] == "steer" {
                    let turn = params["turnId"]
                        .as_str()
                        .context("Steering requires an active turn")?;
                    self.rpc(
                        "turn/steer",
                        json!({"threadId":thread,"expectedTurnId":turn,"input":q[index].input}),
                    )
                    .await?;
                }
                let item = q.remove(index).context("Missing prompt")?;
                if q.is_empty() {
                    state.threads.remove(thread);
                }
                self.changed.notify_one();
                return Ok(item.input);
            }
            Some("list") => {}
            _ => anyhow::bail!("Unknown queue action"),
        }
        Ok(json!(
            state
                .threads
                .get(thread)
                .into_iter()
                .flatten()
                .map(|e| (
                    e.id,
                    match &e.error {
                        Some(err) => format!("{} · {err}", e.display),
                        None => e.display.clone(),
                    }
                ))
                .collect::<Vec<_>>()
        ))
    }
}
