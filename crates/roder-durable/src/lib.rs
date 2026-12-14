//! Durable Roder turns. Keep external I/O outside store calls.
#[cfg(feature = "s3")]
pub mod archive;
pub mod billing;
mod checkpoint;
#[cfg(test)]
mod codec_bench;
mod kernel;
#[cfg(feature = "s3")]
pub mod maintenance;
pub mod payload;
pub mod postgres;
pub mod profile;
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
    checkpoint: Option<Box<State>>,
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
    pub tenant: String,
    pub lease: Lease,
    pub effect: Effect,
}

#[derive(Debug, Serialize)]
pub enum Effect {
    Infer(Box<AgentInferenceRequest>),
    Tool(ToolCallCompleted),
}

// Count encoded bytes without allocating and immediately discarding each event.
struct StreamBudget(usize);

impl std::io::Write for StreamBudget {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(bytes.len())
            .ok_or_else(|| std::io::Error::other("round too large"))?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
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
                let mut budget = StreamBudget(4 * 1024 * 1024);
                while let Some(event) = stream.try_next().await? {
                    ensure!(events.len() < 65536, "round too large");
                    serde_json::to_writer(&mut budget, &event)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_budget_matches_wire_size_across_events() {
        let text = "escaped\n\"\\\u{0001}\u{2603}";
        let size = serde_json::to_vec(text).unwrap().len();
        let mut budget = StreamBudget(2 * size);
        serde_json::to_writer(&mut budget, text).unwrap();
        assert_eq!(budget.0, size);
        serde_json::to_writer(&mut budget, text).unwrap();
        assert_eq!(budget.0, 0);
        assert!(serde_json::to_writer(&mut budget, text).is_err());
    }
}
