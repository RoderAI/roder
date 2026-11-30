mod child_loop;
mod policy;
#[cfg(test)]
mod scheduling_tests;
mod usage;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::Mutex as StdMutex;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use roder_api::events::{ThreadId, TurnId};
use roder_api::extension::{InferenceEngineId, SubagentDispatcherId};
use roder_api::inference::InferenceEngine;
use roder_api::subagents::{
    SubagentDefinition, SubagentDispatcher, SubagentExitReason, SubagentLane, SubagentRequest,
    SubagentResult,
};
use roder_api::tools::{ToolExecutionHandles, ToolRegistry};
use roder_api::trace::{ParentTurnRef, SubagentTraceSink, SubagentTraceStatus};
use tokio::sync::Semaphore;

use crate::trace::{
    TraceIds, TraceSummaryArgs, emit_trace_created, emit_trace_failed, trace_summary,
};
use policy::{
    ActiveLaneGuard, build_filtered_tool_registry, effective_lane_for_definition,
    effective_max_concurrent, filter_tools_for_request,
};
use usage::{CancellationTraceGuard, ChildRunContext, DispatchUsage};

tokio::task_local! {
    static DISPATCH_DEPTH: usize;
}

#[derive(Clone, Default)]
pub struct InferenceEngineRegistry {
    engines: BTreeMap<InferenceEngineId, Arc<dyn InferenceEngine>>,
    default_engine: Option<InferenceEngineId>,
}

impl InferenceEngineRegistry {
    pub fn new() -> Self {
        std::default::Default::default()
    }

    pub fn insert(&mut self, engine: Arc<dyn InferenceEngine>) {
        let id = engine.id();
        self.default_engine.get_or_insert_with(|| id.clone());
        self.engines.insert(id, engine);
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn InferenceEngine>> {
        self.engines.get(id).cloned()
    }

    pub fn default_engine(&self) -> Option<Arc<dyn InferenceEngine>> {
        self.default_engine
            .as_deref()
            .and_then(|id| self.engines.get(id))
            .cloned()
    }
}

#[derive(Debug, Clone)]
pub struct InProcessDispatcherConfig {
    pub id: SubagentDispatcherId,
    pub default_agent: String,
    pub default_provider: Option<String>,
    pub default_model: String,
    pub max_concurrent: usize,
    pub max_depth: usize,
    pub default_timeout_seconds: u64,
    pub include_child_transcript: bool,
    pub default_max_turns: u32,
    pub default_max_result_chars: usize,
}

impl Default for InProcessDispatcherConfig {
    fn default() -> Self {
        Self {
            id: "in-process-subagents".to_string(),
            default_agent: "explore".to_string(),
            default_provider: None,
            default_model: "mock".to_string(),
            max_concurrent: 16,
            max_depth: 1,
            default_timeout_seconds: 180,
            include_child_transcript: false,
            default_max_turns: 8,
            default_max_result_chars: 4000,
        }
    }
}

pub struct InProcessDispatcher {
    config: InProcessDispatcherConfig,
    definitions: BTreeMap<String, SubagentDefinition>,
    // Task 2 intentionally stays outside the core crate: engines and tools are injected here.
    // Host/runtime/app-server wiring belongs to later roadmap tasks.
    engines: InferenceEngineRegistry,
    parent_tools: ToolRegistry,
    semaphore: Arc<Semaphore>,
    active_lanes: Arc<StdMutex<BTreeMap<String, usize>>>,
}

impl InProcessDispatcher {
    pub fn new(
        config: InProcessDispatcherConfig,
        definitions: Vec<SubagentDefinition>,
        engines: InferenceEngineRegistry,
        parent_tools: ToolRegistry,
    ) -> anyhow::Result<Self> {
        if config.max_concurrent == 0 {
            bail!("max_concurrent must be at least 1");
        }
        let mut mapped = BTreeMap::new();
        for definition in definitions {
            if mapped
                .insert(definition.agent_type.clone(), definition)
                .is_some()
            {
                bail!("duplicate subagent definition");
            }
        }
        Ok(Self {
            semaphore: Arc::new(Semaphore::new(config.max_concurrent)),
            config,
            definitions: mapped,
            engines,
            parent_tools,
            active_lanes: Arc::new(StdMutex::new(BTreeMap::new())),
        })
    }

    pub fn filtered_tool_registry(
        &self,
        definition: &SubagentDefinition,
        request_tools: Option<&[String]>,
    ) -> anyhow::Result<ToolRegistry> {
        build_filtered_tool_registry(&self.parent_tools, definition, request_tools)
    }

    fn preflight_request(&self, request: &SubagentRequest) -> anyhow::Result<()> {
        let agent_type = request
            .subagent_type
            .as_deref()
            .unwrap_or(self.config.default_agent.as_str());
        let definition = self
            .definitions
            .get(agent_type)
            .with_context(|| format!("unknown subagent type {agent_type:?}"))?;
        self.filtered_tool_registry_for_request(definition, request)
            .map(|_| ())
    }

    pub(super) fn filtered_tool_registry_for_request(
        &self,
        definition: &SubagentDefinition,
        request: &SubagentRequest,
    ) -> anyhow::Result<ToolRegistry> {
        filter_tools_for_request(&self.parent_tools, definition, request)
    }

    pub async fn dispatch_at_depth(
        &self,
        depth: usize,
        parent_thread_id: ThreadId,
        parent_turn_id: TurnId,
        request: SubagentRequest,
    ) -> anyhow::Result<SubagentResult> {
        self.dispatch_at_depth_with_trace(
            depth,
            parent_thread_id,
            parent_turn_id,
            request,
            None,
            ToolExecutionHandles::default(),
        )
        .await
    }

    async fn dispatch_at_depth_with_trace(
        &self,
        depth: usize,
        parent_thread_id: ThreadId,
        parent_turn_id: TurnId,
        request: SubagentRequest,
        trace_sink: Option<Arc<dyn SubagentTraceSink>>,
        handles: ToolExecutionHandles,
    ) -> anyhow::Result<SubagentResult> {
        if depth >= self.config.max_depth {
            bail!(
                "subagent max_depth {} exceeded at depth {}",
                self.config.max_depth,
                depth
            );
        }
        self.preflight_request(&request)?;

        let trace_ids = TraceIds {
            trace_id: uuid::Uuid::new_v4().to_string(),
            child_thread_id: uuid::Uuid::new_v4().to_string(),
            child_turn_id: uuid::Uuid::new_v4().to_string(),
        };
        let parent = ParentTurnRef {
            thread_id: parent_thread_id.clone(),
            turn_id: parent_turn_id.clone(),
        };
        // Resolve the role before lane accounting so ReadOnly/AutoEdit/Default
        // definitions do not all collapse onto the Scout lane cap when the
        // model omits an explicit `lane` argument.
        let agent_type = request
            .subagent_type
            .as_deref()
            .unwrap_or(self.config.default_agent.as_str());
        let definition = self
            .definitions
            .get(agent_type)
            .with_context(|| format!("unknown subagent type {agent_type:?}"))?;
        let lane = effective_lane_for_definition(&request, definition);
        let started_at = Instant::now();
        emit_trace_created(
            trace_sink.as_deref(),
            trace_summary(TraceSummaryArgs {
                trace_ids: &trace_ids,
                parent: &parent,
                request: &request,
                default_role: self.config.default_agent.as_str(),
                model: request.model.clone(),
                status: SubagentTraceStatus::Queued,
                started_at,
                usage: None,
                latest_activity: Some("queued".to_string()),
                error_summary: None,
                exit_reason: None,
            }),
        )
        .await;

        let permit = match self
            .semaphore
            .clone()
            .try_acquire_owned()
            .context("subagent max_concurrent limit reached")
        {
            Ok(permit) => permit,
            Err(err) => {
                let summary = trace_summary(TraceSummaryArgs {
                    trace_ids: &trace_ids,
                    parent: &parent,
                    request: &request,
                    default_role: self.config.default_agent.as_str(),
                    model: request.model.clone(),
                    status: SubagentTraceStatus::Failed,
                    started_at,
                    usage: None,
                    latest_activity: Some("concurrency limit reached".to_string()),
                    error_summary: Some(err.to_string()),
                    exit_reason: Some(SubagentExitReason::Failed),
                });
                emit_trace_failed(trace_sink.as_deref(), summary, err.to_string()).await;
                return Err(err);
            }
        };
        let lane_guard = match ActiveLaneGuard::try_acquire(
            self.active_lanes.clone(),
            lane,
            effective_max_concurrent(&request, lane, self.config.max_concurrent),
        ) {
            Ok(guard) => guard,
            Err(err) => {
                let summary = trace_summary(TraceSummaryArgs {
                    trace_ids: &trace_ids,
                    parent: &parent,
                    request: &request,
                    default_role: self.config.default_agent.as_str(),
                    model: request.model.clone(),
                    status: SubagentTraceStatus::Failed,
                    started_at,
                    usage: None,
                    latest_activity: Some(format!(
                        "{} lane concurrency limit reached",
                        lane.as_str()
                    )),
                    error_summary: Some(err.to_string()),
                    exit_reason: Some(SubagentExitReason::Failed),
                });
                emit_trace_failed(trace_sink.as_deref(), summary, err.to_string()).await;
                return Err(err);
            }
        };
        let timeout = request
            .timeout_seconds
            .or_else(|| request.lane.map(|lane| lane.preset().timeout_seconds))
            .unwrap_or(self.config.default_timeout_seconds);
        let timeout_summary_request = request.clone();
        let timeout_trace_ids = trace_ids.clone();
        let timeout_parent = parent.clone();
        let timeout_model = request
            .model
            .clone()
            .or_else(|| definition.model.clone())
            .or_else(|| Some(self.config.default_model.clone()));
        let usage = DispatchUsage::default();
        let mut cancellation_guard = CancellationTraceGuard::new(
            trace_sink.clone(),
            trace_summary(TraceSummaryArgs {
                trace_ids: &trace_ids,
                parent: &parent,
                request: &request,
                default_role: self.config.default_agent.as_str(),
                model: timeout_model.clone(),
                status: SubagentTraceStatus::Cancelled,
                started_at,
                usage: None,
                latest_activity: Some("cancelled".to_string()),
                error_summary: Some("subagent cancelled".to_string()),
                exit_reason: Some(SubagentExitReason::Cancelled),
            }),
            usage.clone(),
            started_at,
        );
        let run = DISPATCH_DEPTH.scope(depth + 1, async {
            self.run_child_loop(
                request,
                trace_sink.clone(),
                handles,
                ChildRunContext {
                    parent,
                    trace_ids,
                    started_at,
                    usage: usage.clone(),
                },
            )
            .await
        });
        let result = tokio::time::timeout(Duration::from_secs(timeout), run).await;
        drop(lane_guard);
        drop(permit);
        let result = match result {
            Ok(Ok(result)) => Ok(result),
            Ok(Err(err)) => {
                let summary = trace_summary(TraceSummaryArgs {
                    trace_ids: &timeout_trace_ids,
                    parent: &timeout_parent,
                    request: &timeout_summary_request,
                    default_role: self.config.default_agent.as_str(),
                    model: timeout_model.clone(),
                    status: SubagentTraceStatus::Failed,
                    started_at,
                    usage: usage.snapshot(),
                    latest_activity: Some("failed".to_string()),
                    error_summary: Some(err.to_string()),
                    exit_reason: Some(SubagentExitReason::Failed),
                });
                emit_trace_failed(trace_sink.as_deref(), summary, err.to_string()).await;
                Err(err)
            }
            Err(_) => {
                let usage = usage.snapshot();
                let summary = trace_summary(TraceSummaryArgs {
                    trace_ids: &timeout_trace_ids,
                    parent: &timeout_parent,
                    request: &timeout_summary_request,
                    default_role: self.config.default_agent.as_str(),
                    model: timeout_model.clone(),
                    status: SubagentTraceStatus::Failed,
                    started_at,
                    usage: usage.clone(),
                    latest_activity: Some("timed out".to_string()),
                    error_summary: Some("subagent timed out".to_string()),
                    exit_reason: Some(SubagentExitReason::Timeout),
                });
                emit_trace_failed(
                    trace_sink.as_deref(),
                    summary,
                    "subagent timed out".to_string(),
                )
                .await;
                Ok(SubagentResult {
                    thread_id: timeout_trace_ids.child_thread_id,
                    turn_id: timeout_trace_ids.child_turn_id,
                    agent_type: "unknown".to_string(),
                    model: timeout_model,
                    final_message: "subagent timed out".to_string(),
                    usage,
                    exit_reason: SubagentExitReason::Timeout,
                    transcript: None,
                    metadata: serde_json::json!({
                        "lane": timeout_summary_request.lane.unwrap_or(SubagentLane::Scout).as_str(),
                        "exit_reason": "timeout",
                        "error": { "kind": "timeout" }
                    }),
                })
            }
        };
        cancellation_guard.disarm();
        result
    }
}

#[async_trait::async_trait]
impl SubagentDispatcher for InProcessDispatcher {
    fn id(&self) -> SubagentDispatcherId {
        self.config.id.clone()
    }

    fn definitions(&self) -> Vec<SubagentDefinition> {
        self.definitions.values().cloned().collect()
    }

    async fn dispatch(
        &self,
        parent_thread_id: ThreadId,
        parent_turn_id: TurnId,
        request: SubagentRequest,
    ) -> anyhow::Result<SubagentResult> {
        let depth = DISPATCH_DEPTH.try_with(|depth| *depth).unwrap_or(0);
        self.dispatch_at_depth(depth, parent_thread_id, parent_turn_id, request)
            .await
    }

    async fn dispatch_traced(
        &self,
        parent_thread_id: ThreadId,
        parent_turn_id: TurnId,
        request: SubagentRequest,
        trace_sink: Option<Arc<dyn SubagentTraceSink>>,
    ) -> anyhow::Result<SubagentResult> {
        let depth = DISPATCH_DEPTH.try_with(|depth| *depth).unwrap_or(0);
        self.dispatch_at_depth_with_trace(
            depth,
            parent_thread_id,
            parent_turn_id,
            request,
            trace_sink,
            ToolExecutionHandles::default(),
        )
        .await
    }

    async fn dispatch_with_context(
        &self,
        parent_thread_id: ThreadId,
        parent_turn_id: TurnId,
        request: SubagentRequest,
        trace_sink: Option<Arc<dyn SubagentTraceSink>>,
        handles: ToolExecutionHandles,
    ) -> anyhow::Result<SubagentResult> {
        let depth = DISPATCH_DEPTH.try_with(|depth| *depth).unwrap_or(0);
        self.dispatch_at_depth_with_trace(
            depth,
            parent_thread_id,
            parent_turn_id,
            request,
            trace_sink,
            handles,
        )
        .await
    }
}
