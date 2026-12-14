//! Opt-in live dispatch. Use one trusted queue per tenant and keep credentials
//! and run-to-thread bindings in the host, not in the checkpoint.
mod queue;

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
pub use queue::{Dispatcher, Queue};
use roder_api::events::{ThreadId, TurnId};
use roder_api::inference::ModelSelection;
use roder_api::remote_runner::ThreadRunnerBinding;
use roder_api::tools::ToolChoice;
use roder_core::Runtime;
use roder_durable::{Effect, Event, Job};

/// Trusted host configuration. A turn ID is also its unique durable run ID.
pub struct Target {
    pub runtime: Arc<Runtime>,
    pub thread: ThreadId,
    pub turn: TurnId,
    pub model: ModelSelection,
    pub runner: Option<ThreadRunnerBinding>,
    pub tools: HashSet<String>,
}

impl Target {
    async fn check_runner(&self) -> Result<()> {
        if !self.tools.is_empty() {
            let expected = self.runner.as_ref().context("remote runner required")?;
            ensure!(
                &self.runtime.durable_runner_binding(&self.thread).await? == expected,
                "remote runner binding changed"
            );
        }
        Ok(())
    }

    /// Prepare from the live runtime, narrowing (never extending) its tools.
    pub async fn start(&self, queue: &Queue, tenant: String, input: String) -> Result<()> {
        self.check_runner().await?;
        let mut request = self
            .runtime
            .prepare_durable_turn(&self.thread, &self.turn, input)
            .await?;
        ensure!(request.model == self.model, "unexpected model");
        request.tools.retain(|spec| self.tools.contains(&spec.name));
        if request.tools.is_empty() {
            request.tool_choice = ToolChoice::None;
        }
        queue.start(tenant, self.turn.clone(), request).await
    }
}

/// The host resolves `run()` to its trusted target before dispatching.
pub struct Pending<'a> {
    queue: &'a Queue,
    job: Job,
}

impl Pending<'_> {
    pub fn tenant(&self) -> &str {
        &self.job.tenant
    }

    pub fn run(&self) -> &str {
        &self.job.lease.run
    }

    pub fn effect(&self) -> &Effect {
        &self.job.effect
    }

    pub fn operation_id(&self) -> String {
        self.job.lease.operation_id()
    }

    /// Commit an independently verified result instead of repeating the operation.
    pub async fn reconcile(self, event: Event) -> Result<()> {
        self.queue.complete(self.job.lease, event).await
    }

    /// Reserve this operation in the store before any external dispatch.
    /// On error, do not automatically retry: external effects may have occurred.
    pub async fn dispatch(self, target: &Target, timeout: Duration) -> Result<()> {
        ensure!(self.run() == target.turn, "wrong run");
        let Job {
            mut lease, effect, ..
        } = self.job;
        match &effect {
            Effect::Infer(request) => {
                ensure!(request.model == target.model, "unexpected model");
                ensure!(
                    request
                        .tools
                        .iter()
                        .all(|tool| target.tools.contains(&tool.name)),
                    "tool outside host allowlist"
                );
            }
            Effect::Tool(call) => {
                ensure!(target.tools.contains(&call.name), "unauthorized tool");
            }
        }
        target.check_runner().await?;
        // Recheck ownership after potentially slow host authorization.
        lease = self.queue.reserve_and_renew(lease).await?;
        let execute = target
            .runtime
            .execute_durable_effect(&target.thread, &target.turn, effect);
        tokio::pin!(execute);
        let mut heartbeat = tokio::time::interval(queue::LEASE / 3);
        heartbeat.tick().await;
        let (lease, event) = tokio::time::timeout(timeout, async {
            loop {
                tokio::select! {
                    event = &mut execute => return Ok::<_, anyhow::Error>((lease, event?)),
                    _ = heartbeat.tick() => lease = self.queue.renew(lease).await?,
                }
            }
        })
        .await
        .context("dispatch timed out; reconcile before retry")??;
        self.queue.complete(lease, event).await
    }
}
