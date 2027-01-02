//! Which phase an agent belongs to, and how far each phase has got.

use roder_api::dynamic_workflows::{
    WorkflowAgentRun, WorkflowAgentStatus, WorkflowPhase, WorkflowPhaseStatus, WorkflowRun,
    WorkflowScript,
};
use time::OffsetDateTime;

/// A script without phases gets one named after itself.
pub(crate) fn initial(script: &WorkflowScript) -> Vec<WorkflowPhase> {
    let phase = |name: &str, description: Option<String>| WorkflowPhase {
        phase_id: name.to_string(),
        name: name.to_string(),
        status: WorkflowPhaseStatus::Queued,
        description,
        queued_agents: 0,
        completed_agents: 0,
        failed_agents: 0,
        started_at: None,
        completed_at: None,
    };
    if script.phases.is_empty() {
        return vec![phase(&script.name, None)];
    }
    script
        .phases
        .iter()
        .map(|declared| phase(&declared.title, declared.detail.clone()))
        .collect()
}

/// Splits `"Phase/name"`. An agent without a known phase joins the latest one.
pub(crate) fn place(run: &WorkflowRun, label: Option<&str>, seq: u64) -> (String, String) {
    let declared = label.and_then(|label| {
        let (title, name) = label.split_once('/')?;
        let phase = run.phases.iter().find(|phase| phase.name == title.trim())?;
        Some((phase.phase_id.clone(), name.trim().to_string()))
    });
    declared.unwrap_or_else(|| {
        let latest = run
            .phases
            .iter()
            .rfind(|phase| phase.started_at.is_some())
            .or(run.phases.first());
        (
            latest
                .map(|phase| phase.phase_id.clone())
                .unwrap_or_default(),
            label.map_or_else(|| format!("agent {}", seq + 1), str::to_string),
        )
    })
}

/// Recounts every phase and returns the ones that started or ended.
pub(crate) fn refresh(run: &mut WorkflowRun, ended: bool) -> Vec<WorkflowPhase> {
    let now = OffsetDateTime::now_utc();
    let latest = run.phases.iter().rposition(|phase| {
        run.agents
            .iter()
            .any(|agent| agent.phase_id == phase.phase_id)
    });
    let agents = &run.agents;
    let mut changed = Vec::new();
    for (index, phase) in run.phases.iter_mut().enumerate() {
        let count = |matches: &dyn Fn(&WorkflowAgentRun) -> bool| {
            agents
                .iter()
                .filter(|agent| agent.phase_id == phase.phase_id && matches(agent))
                .count() as u32
        };
        let working = count(&|agent| !agent.status.is_final());
        let completed = count(&|agent| agent.status == WorkflowAgentStatus::Completed);
        let failed = count(&|agent| agent.status.is_failure());
        phase.queued_agents = working;
        phase.completed_agents = completed;
        phase.failed_agents = failed;
        // More agents may still join the latest phase.
        let over = ended || latest.is_some_and(|latest| index < latest);
        let status = match (working + completed + failed, over) {
            (0, false) => WorkflowPhaseStatus::Queued,
            (0, true) => WorkflowPhaseStatus::Skipped,
            _ if working > 0 || !over => WorkflowPhaseStatus::Running,
            _ if completed == 0 => WorkflowPhaseStatus::Failed,
            _ => WorkflowPhaseStatus::Completed,
        };
        if status == phase.status {
            continue;
        }
        phase.status = status;
        if status == WorkflowPhaseStatus::Running {
            phase.started_at.get_or_insert(now);
            phase.completed_at = None;
        } else {
            phase.completed_at = phase.started_at.map(|_| now);
        }
        changed.push(phase.clone());
    }
    changed
}
