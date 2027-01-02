/// `eprintln!` that ignores a closed stderr. `eprintln!` panics there, and
/// release builds abort on panic, which would take every running turn down.
macro_rules! warn_stderr {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($arg)*);
    }};
}

mod agent_control_tools;
pub mod artifacts;
pub mod bus;
mod compaction;
mod compaction_runtime;
mod compaction_summary;
mod context_window;
pub mod conversation_forks;
mod deadline_policy;
mod event_sink_dispatch;
pub mod execution_lease;
pub mod external_tools;
pub mod fake_provider;
pub mod forks;
mod goals;
pub mod hooks;
mod image_tokens;
pub mod inference_routing;
mod instructions;
pub mod media_artifacts;
pub mod media_generation;
pub mod model_profiles;
#[cfg(test)]
mod native_compaction_policy_tests;
pub mod policy_gate;
mod prompt_accounting;
mod provider_compaction;
mod reliability;
mod retrieval_metrics;
pub mod review;
mod roadmap;
pub mod runtime;
mod skills;
mod speed_policy;
mod subagent_traces;
pub mod teams;
mod thread_events;
mod thread_item_cache;
mod tool_execution;
mod tool_output;
mod tool_preview;
mod tool_result_images;
mod tool_scheduling;
pub mod tool_search;
mod tool_validation;
mod transcript;
mod transcript_compaction;
mod transcript_recovery;
mod turn_answer;
mod verification_gate;
pub mod workflows;
mod workspace_changes;
mod workspace_tools;

pub use bus::*;
pub use compaction_runtime::ForceCompactOutcome;
pub use context_window::model_context_budgets;
pub use conversation_forks::{ForkThreadOutcome, ForkThreadRequest};
pub use goals::*;
pub use instructions::*;
pub use reliability::RuntimeReliabilityConfig;
pub use runtime::*;
pub use teams::*;
pub use workflows::*;

pub use execution_lease::RuntimeExecutionLease;
