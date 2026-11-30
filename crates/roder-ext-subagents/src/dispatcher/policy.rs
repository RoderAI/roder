use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::Mutex as StdMutex;

use anyhow::{Context, bail};
use roder_api::subagents::{
    SUBAGENT_SUMMARY_CONTRACT, SubagentDefinition, SubagentLane, SubagentPermissionMode,
    SubagentRequest,
};
use roder_api::tools::ToolRegistry;

/// Absolute safety ceiling for a single lane, even when the lead requests a
/// very large fanout ("spawn 50 agents"). Keeps process memory bounded.
const LANE_MAX_CONCURRENT_HARD_CEILING: usize = 32;

pub(super) struct ActiveLaneGuard {
    active_lanes: Arc<StdMutex<BTreeMap<String, usize>>>,
    key: String,
}

impl ActiveLaneGuard {
    pub(super) fn try_acquire(
        active_lanes: Arc<StdMutex<BTreeMap<String, usize>>>,
        lane: SubagentLane,
        max_concurrent: usize,
    ) -> anyhow::Result<Self> {
        if max_concurrent == 0 {
            bail!(
                "subagent {} lane max_concurrent must be at least 1",
                lane.as_str()
            );
        }
        let key = lane.as_str().to_string();
        {
            let mut active = active_lanes.lock().unwrap();
            let count = active.entry(key.clone()).or_insert(0);
            if *count >= max_concurrent {
                bail!(
                    "subagent {} lane max_concurrent limit {max_concurrent} reached",
                    lane.as_str()
                );
            }
            *count += 1;
        }
        Ok(Self { active_lanes, key })
    }
}

impl Drop for ActiveLaneGuard {
    fn drop(&mut self) {
        let mut active = self.active_lanes.lock().unwrap();
        if let Some(count) = active.get_mut(&self.key) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                active.remove(&self.key);
            }
        }
    }
}

pub(super) fn effective_lane_for_definition(
    request: &SubagentRequest,
    definition: &SubagentDefinition,
) -> SubagentLane {
    request.lane.unwrap_or(match definition.permission_mode {
        SubagentPermissionMode::ReadOnly => SubagentLane::Scout,
        SubagentPermissionMode::AutoEdit => SubagentLane::Editor,
        SubagentPermissionMode::Default => SubagentLane::Reviewer,
    })
}

/// Resolve how many concurrent children a lane may run for this request.
///
/// The lane preset is the **default** for Scout/Editor/Reviewer. When the lead
/// passes `max_concurrent` (for example after the user says "spawn 20 agents"),
/// that value is honored up to the dispatcher global cap and the hard ceiling.
/// Runner stays hard-capped at its preset because concurrent shells are unsafe
/// by default.
pub(super) fn effective_max_concurrent(
    request: &SubagentRequest,
    lane: SubagentLane,
    dispatcher_cap: usize,
) -> usize {
    let default_cap = lane.preset().max_concurrent.max(1);
    let requested = request.max_concurrent.unwrap_or(default_cap).max(1);
    let ceiling = match lane {
        SubagentLane::Runner => default_cap,
        SubagentLane::Scout | SubagentLane::Editor | SubagentLane::Reviewer => dispatcher_cap
            .clamp(
                default_cap.min(LANE_MAX_CONCURRENT_HARD_CEILING),
                LANE_MAX_CONCURRENT_HARD_CEILING,
            )
            .max(1),
    };
    requested.min(ceiling)
}

pub(super) fn build_filtered_tool_registry(
    parent_tools: &ToolRegistry,
    definition: &SubagentDefinition,
    request_tools: Option<&[String]>,
) -> anyhow::Result<ToolRegistry> {
    let allow = if let Some(request_tools) = request_tools {
        for tool in request_tools {
            if !definition.tools.iter().any(|allowed| allowed == tool) {
                bail!(
                    "requested tool {tool:?} is not allowed by subagent {:?}",
                    definition.agent_type
                );
            }
        }
        request_tools.to_vec()
    } else {
        definition.tools.clone()
    };

    register_allowed_tools(parent_tools, allow)
}

pub(super) fn filter_tools_for_request(
    parent_tools: &ToolRegistry,
    definition: &SubagentDefinition,
    request: &SubagentRequest,
) -> anyhow::Result<ToolRegistry> {
    let mut allow = definition.tools.clone();
    apply_explicit_tool_restriction(definition, &mut allow, request.tools.as_deref())?;
    apply_explicit_tool_restriction(definition, &mut allow, request.allowed_tools.as_deref())?;
    if let Some(lane) = request.lane {
        let before_lane_filter = allow.len();
        apply_lane_tool_restriction(&mut allow, lane);
        if before_lane_filter > 0 && allow.is_empty() {
            bail!(
                "subagent {:?} has no tools compatible with the {} lane; lanes only restrict a role's declared tools. Choose a configured role with compatible tools or use spawn_agent for generic repository work",
                definition.agent_type,
                lane.as_str(),
            );
        }
    }

    register_allowed_tools(parent_tools, allow)
}

fn register_allowed_tools(
    parent_tools: &ToolRegistry,
    allow: Vec<String>,
) -> anyhow::Result<ToolRegistry> {
    let mut child = ToolRegistry::default();
    for name in allow {
        let tool = parent_tools
            .get(&name)
            .with_context(|| format!("subagent tool {name:?} is not registered"))?;
        child.register(tool)?;
    }
    Ok(child)
}

fn apply_explicit_tool_restriction(
    definition: &SubagentDefinition,
    allow: &mut Vec<String>,
    restriction: Option<&[String]>,
) -> anyhow::Result<()> {
    let Some(restriction) = restriction else {
        return Ok(());
    };
    for tool in restriction {
        if !definition.tools.iter().any(|allowed| allowed == tool) {
            bail!(
                "requested tool {tool:?} is not allowed by subagent {:?}",
                definition.agent_type
            );
        }
    }
    allow.retain(|tool| restriction.iter().any(|requested| requested == tool));
    Ok(())
}

fn apply_lane_tool_restriction(allow: &mut Vec<String>, lane: SubagentLane) {
    let preset = lane.preset();
    allow.retain(|tool| preset.allowed_tools.iter().any(|allowed| allowed == tool));
}

pub(super) fn subagent_developer_instructions(
    lane: SubagentLane,
    request: &SubagentRequest,
) -> String {
    let preset = lane.preset();
    let mut instructions = format!(
        "Subagent lane: {}. Lane purpose: {} {}",
        lane.as_str(),
        preset.description,
        SUBAGENT_SUMMARY_CONTRACT
    );
    if let Some(parent_deadline_seconds) = request.parent_deadline_seconds {
        instructions.push_str(&format!(
            " Parent deadline budget: {parent_deadline_seconds} seconds."
        ));
    }
    instructions
}

#[cfg(test)]
mod concurrency_tests {
    use roder_api::subagents::{SubagentLane, SubagentRequest};

    use super::{LANE_MAX_CONCURRENT_HARD_CEILING, effective_max_concurrent};

    fn request_with_max(max: Option<usize>) -> SubagentRequest {
        SubagentRequest {
            description: "fanout".to_string(),
            prompt: "go".to_string(),
            subagent_type: None,
            model: None,
            provider: None,
            tools: None,
            lane: None,
            max_concurrent: max,
            allowed_tools: None,
            parent_deadline_seconds: None,
            inputs: None,
            timeout_seconds: None,
        }
    }

    #[test]
    fn scout_default_allows_parallel_research_fanout() {
        let request = request_with_max(None);
        assert_eq!(
            effective_max_concurrent(&request, SubagentLane::Scout, 16),
            SubagentLane::Scout.preset().max_concurrent
        );
        assert!(SubagentLane::Scout.preset().max_concurrent >= 10);
    }

    #[test]
    fn scout_max_concurrent_request_can_raise_lane_default() {
        let request = request_with_max(Some(20));
        assert_eq!(
            effective_max_concurrent(&request, SubagentLane::Scout, 16),
            16,
            "dispatcher global cap still bounds the raise"
        );
        assert_eq!(
            effective_max_concurrent(&request, SubagentLane::Scout, 32),
            20
        );
    }

    #[test]
    fn scout_max_concurrent_never_exceeds_hard_ceiling() {
        let request = request_with_max(Some(200));
        assert_eq!(
            effective_max_concurrent(&request, SubagentLane::Scout, 200),
            LANE_MAX_CONCURRENT_HARD_CEILING
        );
    }

    #[test]
    fn runner_lane_stays_hard_capped_at_preset() {
        let request = request_with_max(Some(8));
        assert_eq!(
            effective_max_concurrent(&request, SubagentLane::Runner, 16),
            SubagentLane::Runner.preset().max_concurrent
        );
    }
}
