//! Durable Roder turns. Keep external I/O outside store calls.
#[cfg(all(feature = "s3", not(target_arch = "wasm32")))]
pub mod archive;
#[cfg(not(target_arch = "wasm32"))]
pub mod billing;
mod checkpoint;
#[cfg(test)]
mod codec_bench;
mod kernel;
#[cfg(all(feature = "s3", not(target_arch = "wasm32")))]
pub mod maintenance;
#[cfg(not(target_arch = "wasm32"))]
pub mod payload;
#[cfg(not(target_arch = "wasm32"))]
pub mod postgres;
#[cfg(not(target_arch = "wasm32"))]
pub mod profile;
mod start;
#[cfg(not(target_arch = "wasm32"))]
mod store;

pub use kernel::{Event, Outcome, State};
pub use start::Start;
#[cfg(not(target_arch = "wasm32"))]
pub use store::{Status, Store};

use roder_api::inference::{AgentInferenceRequest, ToolCallCompleted};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub enum Effect {
    Infer(Box<AgentInferenceRequest>),
    Tool(ToolCallCompleted),
}

#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(target_arch = "wasm32")]
mod worker;
#[cfg(not(target_arch = "wasm32"))]
use native::cpu_ns;
#[cfg(not(target_arch = "wasm32"))]
pub use native::{Job, Lease};
