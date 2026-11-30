use roder_protocol::*;

use crate::router::RpcRouter;
use crate::server::{AppServer, internal_error};

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .typed("tasks/submit", |s, p| Box::pin(s.handle_tasks_submit(p)))
        .no_params("tasks/list", |s| Box::pin(s.handle_tasks_list()))
        .typed("tasks/get", |s, p| Box::pin(s.handle_tasks_get(p)))
        .typed("tasks/cancel", |s, p| Box::pin(s.handle_tasks_cancel(p)))
        .no_params("tasks/subscribe", |s| Box::pin(s.handle_tasks_subscribe()))
        .default_params("processes/list", |s, p| {
            Box::pin(s.handle_processes_list(p))
        })
        .typed("processes/get", |s, p| Box::pin(s.handle_processes_get(p)))
        .typed("processes/stop", |s, p| {
            Box::pin(s.handle_processes_stop(p))
        })
        .default_params("processes/stopAll", |s, p| {
            Box::pin(s.handle_processes_stop_all(p))
        })
        .no_params("processes/subscribe", |s| {
            Box::pin(s.handle_processes_subscribe())
        });
}

impl AppServer {
    async fn handle_tasks_submit(
        &self,
        params: TasksSubmitParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let task = self.submit_task(params).await?;
        Ok(serde_json::to_value(TasksSubmitResult { task }).unwrap())
    }

    pub(crate) async fn submit_task(
        &self,
        params: TasksSubmitParams,
    ) -> Result<roder_api::tasks::TaskHandle, JsonRpcError> {
        let runtime_cfg = self.runtime.status().await;
        let workspace = params.workspace.or(runtime_cfg.workspace).or_else(|| {
            std::env::current_dir()
                .ok()
                .map(|path| path.display().to_string())
        });
        let runner_destination = runtime_cfg.remote_runner_destination.clone();
        let runner_session = if let Some(destination) = runner_destination.clone() {
            let provider = self
                .runtime
                .registry()
                .remote_runner_providers
                .iter()
                .find(|provider| provider.id() == destination.provider_id)
                .cloned()
                .ok_or_else(|| {
                    internal_error(anyhow::anyhow!(
                        "remote runner provider {:?} is not installed",
                        destination.provider_id
                    ))
                })?;
            Some(
                provider
                    .create_session(destination)
                    .await
                    .map_err(internal_error)?,
            )
        } else {
            None
        };
        self.tasks
            .submit(
                params.executor_id,
                params.input,
                roder_tasks::TaskSubmitOptions {
                    thread_id: params.thread_id.clone(),
                    turn_id: params.turn_id,
                    workspace_root: workspace,
                    runner_destination,
                    runner_session,
                    ..roder_tasks::TaskSubmitOptions::default()
                },
            )
            .await
            .map_err(internal_error)
    }

    async fn handle_tasks_list(&self) -> Result<serde_json::Value, JsonRpcError> {
        Ok(serde_json::to_value(TasksListResult {
            tasks: self.tasks.list().await,
        })
        .unwrap())
    }

    async fn handle_tasks_get(
        &self,
        params: TasksGetParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let task = self
            .tasks
            .get(&params.task_id)
            .await
            .ok_or_else(|| JsonRpcError {
                code: -32602,
                message: format!("unknown task {:?}", params.task_id),
                data: None,
            })?;
        let (logs, dropped_bytes) =
            self.tasks
                .logs(&params.task_id)
                .await
                .ok_or_else(|| JsonRpcError {
                    code: -32602,
                    message: format!("unknown task {:?}", params.task_id),
                    data: None,
                })?;
        Ok(serde_json::to_value(TasksGetResult {
            task,
            logs: logs
                .into_iter()
                .map(|entry| TaskLogDescriptor {
                    stream: entry.stream,
                    chunk: entry.chunk,
                    timestamp: entry.timestamp,
                })
                .collect(),
            dropped_bytes,
        })
        .unwrap())
    }

    async fn handle_tasks_cancel(
        &self,
        params: TasksCancelParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let cancelled = self
            .tasks
            .cancel(&params.task_id, params.reason)
            .await
            .map_err(internal_error)?;
        Ok(serde_json::to_value(TasksCancelResult { cancelled }).unwrap())
    }

    async fn handle_tasks_subscribe(&self) -> Result<serde_json::Value, JsonRpcError> {
        Ok(serde_json::to_value(TasksSubscribeResult {
            subscribed: true,
            event_kinds: vec![
                "task.started".to_string(),
                "task.output".to_string(),
                "task.completed".to_string(),
                "task.failed".to_string(),
                "task.cancelled".to_string(),
            ],
        })
        .unwrap())
    }
}
