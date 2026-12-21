use std::sync::Arc;
use std::time::Duration;

use claude_code_sdk_rust::{ClaudeAgentOptions, StreamEvent, UserMessageInput};
use roder_api::inference::{ProviderTurnCleanup, TurnToolExecutor};
use tokio::sync::mpsc::UnboundedReceiver;

use super::{ClaudeCodeRunner, ClaudeCodeStream};

const MAX_ATTEMPTS: u32 = 10;
const CONTINUE: &str = "The connection was interrupted. Continue the current task from where you left off. Check the state of any interrupted operations before retrying them. Do not repeat completed work.";

pub(super) fn network_failure(message: &str) -> bool {
    let upper = message.to_ascii_uppercase();
    upper
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|word| {
            matches!(
                word,
                "ENOTFOUND"
                    | "EAI_AGAIN"
                    | "ENETUNREACH"
                    | "ENETDOWN"
                    | "EHOSTUNREACH"
                    | "ECONNRESET"
            )
        })
        || upper.contains("CAN'T REACH THE API SERVER")
}

pub(super) struct Reconnect {
    runner: Arc<dyn ClaudeCodeRunner>,
    options: ClaudeAgentOptions,
    executor: Option<Arc<dyn TurnToolExecutor>>,
    cleanup: Option<Arc<dyn ProviderTurnCleanup>>,
    enabled: bool,
    attempts: u32,
}

impl Reconnect {
    pub(super) fn new(
        runner: Arc<dyn ClaudeCodeRunner>,
        options: ClaudeAgentOptions,
        executor: Option<Arc<dyn TurnToolExecutor>>,
        enabled: bool,
    ) -> Self {
        Self {
            runner,
            options,
            executor,
            cleanup: None,
            enabled,
            attempts: 0,
        }
    }

    pub(super) async fn start(
        &mut self,
        input: UserMessageInput,
    ) -> anyhow::Result<UnboundedReceiver<StreamEvent>> {
        let ClaudeCodeStream { events, cleanup } = self
            .runner
            .stream_with_cleanup(self.options.clone(), input)
            .await?;
        if let (Some(cleanup), Some(executor)) = (&cleanup, &self.executor) {
            executor.register_provider_cleanup(cleanup.clone());
        }
        self.cleanup = cleanup;
        Ok(events)
    }

    pub(super) fn retry_delay(&self, message: &str) -> Option<Duration> {
        (self.enabled && self.attempts < MAX_ATTEMPTS && network_failure(message))
            .then(|| Duration::from_secs((2 << self.attempts).min(30)))
    }

    pub(super) async fn resume(
        &mut self,
        session: &str,
        delay: Duration,
    ) -> anyhow::Result<UnboundedReceiver<StreamEvent>> {
        // The SDK returns the failed stream's result after reaping its child.
        if let Some(cleanup) = self.cleanup.take() {
            let _ = cleanup.wait_for_cleanup().await;
        }
        tokio::time::sleep(delay).await;
        self.attempts += 1;
        self.options.resume = Some(session.to_owned());
        self.start(UserMessageInput::Text(CONTINUE.into())).await
    }
}
