//! `roder workflows`: run and inspect workflows from a shell.

use std::path::Path;
use std::sync::Arc;

use anyhow::Context;
use roder_api::dynamic_workflows::{
    WorkflowApprovalDecision, WorkflowRun, WorkflowRunStatus, WorkflowScriptSourceKind,
};
use roder_api::events::{EventReceiver, RoderEvent};
use roder_core::{Runtime, StartWorkflowRequest, WorkflowSelection};
use roder_dynamic_workflows::workflow_arguments;

use crate::{CliOptions, build_runtime_from_config};

const USAGE: &str = "usage: roder workflows <command>

  list                                          saved workflows
  check NAME|FILE [ARGUMENTS]                   try a script on sample answers, free
  run NAME|FILE [--agent-budget N] [ARGUMENTS]  run one and print its report
  runs                                          runs in this folder
  show RUN_ID                                   one run as JSON
  resume RUN_ID [--agent-budget N]              continue an interrupted run

ARGUMENTS is plain text or a JSON object.";

pub(crate) async fn run_workflows_cli(args: &[String]) -> anyhow::Result<()> {
    let Some((command, rest)) = args.split_first() else {
        anyhow::bail!(USAGE);
    };
    if matches!(command.as_str(), "help" | "--help" | "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    let (budget, rest) = take_budget(rest)?;
    let target = || rest.first().context(USAGE);
    let arguments = || workflow_arguments(&rest.get(1..).unwrap_or_default().join(" "));
    let (runtime, _) = build_runtime_from_config(CliOptions::for_turns()).await?;
    match command.as_str() {
        "list" => {
            let listing = runtime.list_workflow_scripts(None).await?;
            for script in listing.scripts {
                let kind = match script.source.kind {
                    WorkflowScriptSourceKind::BuiltIn => "built-in",
                    WorkflowScriptSourceKind::User => "user",
                    WorkflowScriptSourceKind::Workspace => "workspace",
                    WorkflowScriptSourceKind::Generated => "generated",
                };
                println!("{:<24} {kind:<10} {}", script.name, script.description);
            }
            for skipped in listing.skipped {
                eprintln!("skipped {}: {}", skipped.path.display(), skipped.reason);
            }
        }
        "check" => {
            let (script, check) = runtime
                .check_workflow_script(None, selection(target()?)?, &arguments())
                .await?;
            println!(
                "{} finished with sample answers, starting {} agents",
                script.name, check.agents
            );
        }
        "run" => {
            let events = runtime.subscribe_events();
            let run = runtime
                .start_workflow(StartWorkflowRequest {
                    thread_id: None,
                    turn_id: None,
                    workspace: None,
                    script: selection(target()?)?,
                    arguments: arguments(),
                    agent_budget: budget,
                })
                .await?;
            let run = if run.status == WorkflowRunStatus::AwaitingApproval {
                // Naming it on the command line is the approval.
                runtime
                    .approve_workflow(&run.run_id, WorkflowApprovalDecision::RunOnce, None)
                    .await?
            } else {
                run
            };
            finish(&runtime, events, run).await?;
        }
        "resume" => {
            let events = runtime.subscribe_events();
            let run = runtime.resume_workflow(target()?, budget).await?;
            finish(&runtime, events, run).await?;
        }
        "runs" => {
            for run in runtime
                .workflows
                .list(&runtime.workspace().display().to_string())
            {
                let summary = run.summary();
                println!(
                    "{}  {:<16} {:<20} {}/{} agents",
                    run.run_id,
                    format!("{:?}", run.status),
                    run.script.name,
                    summary.completed_agent_count,
                    summary.agent_count
                );
            }
        }
        "show" => {
            let run = runtime.workflows.get(target()?)?;
            println!("{}", serde_json::to_string_pretty(&run)?);
        }
        _ => anyhow::bail!(USAGE),
    }
    Ok(())
}

/// Follows a run to its end, with progress on stderr and the report on stdout.
/// `events` was subscribed before the run started, so none can be missed.
async fn finish(
    runtime: &Arc<Runtime>,
    mut events: EventReceiver,
    run: WorkflowRun,
) -> anyhow::Result<()> {
    let id = run.run_id;
    eprintln!("{} started ({id})", run.script.name);
    let ended = runtime.workflows.wait(&id);
    tokio::pin!(ended);
    let run = loop {
        let event = tokio::select! {
            biased;
            run = &mut ended => break run?,
            event = events.recv() => event,
        };
        let Ok(event) = event.map(|envelope| envelope.event) else {
            continue;
        };
        match event {
            RoderEvent::WorkflowAgentCompleted(event) if event.run_id == id => {
                eprintln!("  done    {}", agent_name(&event.agent));
            }
            RoderEvent::WorkflowAgentFailed(event) if event.run_id == id => {
                eprintln!("  failed  {}: {}", agent_name(&event.agent), event.error);
            }
            RoderEvent::WorkflowRunPaused(event) if event.run_id == id => {
                anyhow::bail!(
                    "{}\nContinue with: roder workflows resume {id} --agent-budget N",
                    event.reason
                );
            }
            RoderEvent::ApprovalRequested(event) => {
                eprintln!(
                    "  denied  {}: nobody can approve it here; run the workflow in Roder, or allow \
                     it with the bypass permission mode",
                    event.tool_name
                );
                runtime
                    .resolve_tool_approval(&event.approval_id, false)
                    .await?;
            }
            _ => {}
        }
    };
    match run.status {
        WorkflowRunStatus::Completed => {
            println!("{}", run.report.unwrap_or_default());
            Ok(())
        }
        WorkflowRunStatus::Failed => {
            anyhow::bail!("the workflow failed: {}", run.error.unwrap_or_default())
        }
        status => anyhow::bail!("the workflow ended as {status:?}"),
    }
}

fn agent_name(agent: &roder_api::dynamic_workflows::WorkflowAgentRun) -> String {
    format!("{}/{}", agent.phase_id, agent.description)
}

/// A path with a `.js` extension is a file; anything else is a saved name.
fn selection(target: &str) -> anyhow::Result<WorkflowSelection> {
    if Path::new(target).extension().is_none_or(|ext| ext != "js") {
        return Ok(WorkflowSelection::Named(target.to_string()));
    }
    let source = std::fs::read_to_string(target).with_context(|| format!("read {target}"))?;
    Ok(WorkflowSelection::Source(source))
}

/// Takes `--agent-budget N` from before the arguments, which may contain
/// anything.
fn take_budget(args: &[String]) -> anyhow::Result<(Option<u32>, Vec<String>)> {
    let mut rest = args.to_vec();
    let Some(at) = rest.iter().take(2).position(|arg| arg == "--agent-budget") else {
        return Ok((None, rest));
    };
    let budget = rest
        .get(at + 1)
        .and_then(|value| value.parse().ok())
        .context("--agent-budget needs a number")?;
    rest.drain(at..at + 2);
    Ok((Some(budget), rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_budget_is_read_only_before_the_arguments() {
        let words = |text: &str| text.split(' ').map(str::to_string).collect::<Vec<_>>();
        for text in ["survey --agent-budget 8 why", "--agent-budget 8 survey why"] {
            let (budget, rest) = take_budget(&words(text)).unwrap();
            assert_eq!((budget, rest), (Some(8), words("survey why")));
        }
        let text = words("survey explain --agent-budget 8");
        assert_eq!(take_budget(&text).unwrap(), (None, text));
        assert!(take_budget(&words("survey --agent-budget many")).is_err());
    }
}
