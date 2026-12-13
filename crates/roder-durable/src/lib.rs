//! Durable Roder turns. Keep external I/O outside store calls.
pub mod billing;
mod kernel;
pub mod postgres;
mod store;

use anyhow::{Result, ensure};
use futures::TryStreamExt;
use roder_api::inference::{
    AgentInferenceRequest, InferenceEngine, InferenceTurnContext, ToolCallCompleted,
    TurnToolExecutor,
};
use serde::{Deserialize, Serialize};

pub use kernel::{Event, Outcome, State};
pub use store::{Status, Store};

#[derive(Serialize, Deserialize)]
pub struct Lease {
    pub run: String,
    pub revision: i64,
    token: String,
    // Optional, trusted in-process hint only. Never accept state from a wire lease.
    #[serde(skip)]
    checkpoint: Option<Box<str>>,
}

impl std::fmt::Debug for Lease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lease")
            .field("run", &self.run)
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

impl Lease {
    /// Stable across lease expiry. Use this key for downstream deduplication.
    pub fn operation_id(&self) -> String {
        format!("{}:{}", self.run, self.revision)
    }
}

#[derive(Debug, Serialize)]
pub struct Job {
    pub lease: Lease,
    pub effect: Effect,
}

#[derive(Debug, Serialize)]
pub enum Effect {
    Infer(Box<AgentInferenceRequest>),
    Tool(ToolCallCompleted),
}

impl Effect {
    /// For stream providers and policy-aware tool executors. The caller must
    /// reconcile ambiguous external side effects before retrying a lease.
    pub async fn execute(
        self,
        engine: &dyn InferenceEngine,
        context: InferenceTurnContext<'_>,
        tools: &dyn TurnToolExecutor,
    ) -> Result<Event> {
        match self {
            Self::Infer(request) => {
                ensure!(
                    context.tool_executor.is_none(),
                    "in-stream tools bypass durable boundaries"
                );
                let mut stream = engine.stream_turn(context, *request).await?;
                let mut events = Vec::new();
                let mut bytes = 0;
                while let Some(event) = stream.try_next().await? {
                    bytes += serde_json::to_vec(&event)?.len();
                    ensure!(
                        bytes <= 4 * 1024 * 1024 && events.len() < 65536,
                        "round too large"
                    );
                    events.push(event);
                }
                Ok(Event::Inference(events))
            }
            Self::Tool(call) => {
                let id = call.id.clone();
                let outcome = tools.execute(call).await?;
                Ok(Event::Tool {
                    id,
                    result: outcome.result,
                    is_error: outcome.is_error,
                })
            }
        }
    }
}

#[cfg(unix)]
fn cpu_ns() -> Result<u64> {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: ts is writable for the duration of the call.
    if unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64)
}

#[cfg(not(unix))]
fn cpu_ns() -> Result<u64> {
    anyhow::bail!("thread CPU accounting requires Unix")
}
