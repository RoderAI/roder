use roder_api::automations::{AutomationDefinition, AutomationRunState, AutomationRunSummary};
use roder_automations::{
    AutomationStore, AutomationSupervisorConfig, AutomationSupervisorHandle, ScheduledOccurrence,
    SystemClock, run_due_tick,
};
use roder_protocol::JsonRpcError;
use roder_tasks::BackgroundRunner;
use tokio::sync::oneshot;

use crate::automation_worker::{AUTOMATION_TASK_EXECUTOR_ID, AutomationTaskInput};

pub(super) fn start_app_server_automation_supervisor(
    tasks: BackgroundRunner,
    config: AutomationSupervisorConfig,
) -> anyhow::Result<Option<AutomationSupervisorHandle>> {
    if !config.enabled {
        return Ok(None);
    }

    let (shutdown_tx, mut shutdown_rx) = oneshot::channel();
    let join = tokio::spawn(async move {
        let Ok(store) = AutomationStore::open(&config.store_path) else {
            return;
        };
        let clock = SystemClock;
        if config.run_missed_on_startup {
            let _ = run_due_tick(&store, &config, &clock);
            drain_due_automation_runs(&tasks, &config).await;
        }
        let mut interval =
            tokio::time::interval(std::time::Duration::from_secs(config.tick_seconds.max(1)));
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    let _ = run_due_tick(&store, &config, &clock);
                    drain_due_automation_runs(&tasks, &config).await;
                }
                _ = &mut shutdown_rx => break,
            }
        }
    });

    Ok(Some(AutomationSupervisorHandle::new(shutdown_tx, join)))
}

async fn drain_due_automation_runs(tasks: &BackgroundRunner, config: &AutomationSupervisorConfig) {
    let Ok(store) = AutomationStore::open(&config.store_path) else {
        return;
    };
    let Ok(due) = store.list_scheduled_occurrences(Some(config.max_due_per_tick as usize)) else {
        return;
    };
    for (definition, occurrence) in due {
        let _ = submit_automation_run_with(tasks, config, definition, occurrence).await;
    }
}

pub(super) async fn submit_automation_run_with(
    tasks: &BackgroundRunner,
    config: &AutomationSupervisorConfig,
    definition: AutomationDefinition,
    occurrence: ScheduledOccurrence,
) -> anyhow::Result<AutomationRunSummary> {
    let store = AutomationStore::open(&config.store_path)?;
    let run_id = uuid::Uuid::new_v4().to_string();
    let lease = store
        .acquire_lease(
            run_id.clone(),
            definition.id.clone(),
            occurrence.occurrence_key.clone(),
            config.server_id.clone(),
            config.server_role.clone(),
            time::OffsetDateTime::now_utc(),
            config.lease_seconds,
        )?
        .ok_or_else(|| {
            anyhow::anyhow!(
                "automation occurrence {:?} is already leased",
                occurrence.occurrence_key
            )
        })?;
    if !store.set_occurrence_state(&occurrence.occurrence_key, "queued", None)? {
        store.record_occurrence(&occurrence, time::OffsetDateTime::now_utc())?;
        let _ = store.set_occurrence_state(&occurrence.occurrence_key, "queued", None)?;
    }
    let queued = AutomationRunSummary {
        run_id: run_id.clone(),
        automation_id: definition.id.clone(),
        occurrence_key: occurrence.occurrence_key.clone(),
        state: AutomationRunState::Queued,
        scheduled_for: occurrence.scheduled_for,
        queued_at: Some(time::OffsetDateTime::now_utc()),
        started_at: None,
        finished_at: None,
        thread_id: None,
        turn_id: None,
        task_id: None,
        server_id: Some(lease.server_id),
        server_role: Some(lease.server_role),
        exit_code: None,
        error: None,
        skip_reason: None,
    };
    store.upsert_run(&queued, time::OffsetDateTime::now_utc())?;
    let task = tasks
        .submit(
            AUTOMATION_TASK_EXECUTOR_ID,
            serde_json::to_value(AutomationTaskInput {
                definition,
                occurrence,
                run_id: run_id.clone(),
            })?,
            roder_tasks::TaskSubmitOptions {
                metadata: serde_json::json!({
                    "automationId": queued.automation_id,
                    "automationRunId": run_id,
                }),
                ..roder_tasks::TaskSubmitOptions::default()
            },
        )
        .await?;
    let queued = AutomationRunSummary {
        task_id: Some(task.task_id),
        ..queued
    };
    store.upsert_run(&queued, time::OffsetDateTime::now_utc())?;
    Ok(queued)
}

pub(super) fn validate_project(cwd: &str) -> anyhow::Result<()> {
    if !std::path::Path::new(cwd).is_dir() {
        anyhow::bail!("automation project path does not exist: {cwd}");
    }
    Ok(())
}

pub(super) fn validate_schedule(
    schedule: &roder_api::automations::AutomationSchedule,
) -> anyhow::Result<()> {
    roder_automations::next_after(schedule, time::OffsetDateTime::now_utc(), true)?;
    Ok(())
}

pub(super) fn unknown_automation(id: &str) -> JsonRpcError {
    JsonRpcError {
        code: -32602,
        message: format!("unknown automation {id:?}"),
        data: None,
    }
}
