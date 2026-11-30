use std::sync::Arc;

use roder_api::events::{RoderEvent, ThreadId, TurnId};
use roder_api::extension::TaskExecutorId;
use roder_api::tasks::{
    TaskCompleted, TaskExecutionContext, TaskFailed, TaskId, TaskOutput, TaskOutputSink,
    TaskOutputStream, TaskOutputWriter, TaskStarted, TaskState,
};
use time::OffsetDateTime;

use super::{BackgroundRunner, TaskSubmitOptions};

impl BackgroundRunner {
    pub(super) async fn run_task(
        &self,
        task_id: TaskId,
        executor_id: TaskExecutorId,
        executor: Arc<dyn roder_api::tasks::TaskExecutor>,
        input: serde_json::Value,
        options: TaskSubmitOptions,
    ) {
        let permit = match self.semaphore.clone().acquire_owned().await {
            Ok(permit) => permit,
            Err(_) => return,
        };
        let _permit = permit;

        let queue_depth = {
            let mut tasks = self.tasks.lock().await;
            let queue_depth = tasks
                .values()
                .filter(|record| record.handle.state == TaskState::Queued)
                .count()
                .saturating_sub(1);
            if let Some(record) = tasks.get_mut(&task_id) {
                if record.handle.state == TaskState::Cancelled {
                    return;
                }
                record.handle.state = TaskState::Running;
                record.handle.started_at = Some(OffsetDateTime::now_utc());
            }
            queue_depth
        };

        self.emit(RoderEvent::TaskStarted(TaskStarted {
            task_id: task_id.clone(),
            executor_id,
            task_kind: executor.spec().kind,
            thread_id: options.thread_id.clone(),
            turn_id: options.turn_id.clone(),
            queue_depth,
            timestamp: OffsetDateTime::now_utc(),
        }));

        let ctx = TaskExecutionContext {
            task_id: task_id.clone(),
            thread_id: options.thread_id.clone(),
            turn_id: options.turn_id.clone(),
            workspace_root: options.workspace_root,
            runner_destination: options.runner_destination,
            runner_session: options.runner_session,
            deadline: options.deadline,
            process_grace_timeout: self.config.process_grace_timeout,
            process_kill_timeout: self.config.process_kill_timeout,
            metadata: options.metadata,
            process_registry: Some(Arc::new(self.processes.clone())),
            output: TaskOutputSink::new(Arc::new(RunnerOutputWriter {
                runner: self.clone(),
                task_id: task_id.clone(),
                thread_id: options.thread_id.clone(),
                turn_id: options.turn_id.clone(),
            })),
        };

        let mut timeout_partial_result = None;
        let result = if let Some(deadline) = options.deadline {
            let now = OffsetDateTime::now_utc();
            let duration = (deadline - now).unsigned_abs();
            let deadline_instant = if deadline > now {
                tokio::time::Instant::now() + duration
            } else {
                tokio::time::Instant::now()
            };
            match tokio::time::timeout_at(deadline_instant, executor.execute(ctx, input)).await {
                Ok(result) => result,
                Err(_) => {
                    let partial = self.partial_result(&task_id).await;
                    timeout_partial_result = Some(partial.clone());
                    self.emit(RoderEvent::TaskOutput(TaskOutput {
                        task_id: task_id.clone(),
                        stream: TaskOutputStream::Log,
                        chunk: format!("task deadline expired; partial result: {partial}"),
                        dropped_bytes: 0,
                        thread_id: options.thread_id.clone(),
                        turn_id: options.turn_id.clone(),
                        timestamp: OffsetDateTime::now_utc(),
                    }));
                    Err(anyhow::anyhow!("task deadline expired"))
                }
            }
        } else {
            executor.execute(ctx, input).await
        };

        match result {
            Ok(payload) => {
                self.finish_task(&task_id, TaskState::Completed).await;
                self.emit(RoderEvent::TaskCompleted(TaskCompleted {
                    task_id,
                    exit_code: payload.exit_code,
                    payload: payload.payload,
                    thread_id: options.thread_id,
                    turn_id: options.turn_id,
                    timestamp: OffsetDateTime::now_utc(),
                }));
            }
            Err(error) => {
                self.finish_task(&task_id, TaskState::Failed).await;
                self.emit(RoderEvent::TaskFailed(TaskFailed {
                    task_id,
                    error: error.to_string(),
                    error_kind: timeout_partial_result
                        .as_ref()
                        .map(|_| "deadline_timeout".to_string()),
                    partial_result: timeout_partial_result,
                    thread_id: options.thread_id,
                    turn_id: options.turn_id,
                    timestamp: OffsetDateTime::now_utc(),
                }));
            }
        }
    }

    async fn finish_task(&self, task_id: &str, state: TaskState) {
        let mut tasks = self.tasks.lock().await;
        if let Some(record) = tasks.get_mut(task_id) {
            if record.handle.state == TaskState::Cancelled {
                return;
            }
            record.handle.state = state;
            record.handle.finished_at = Some(OffsetDateTime::now_utc());
            record.abort_handle = None;
        }
    }

    async fn append_output(
        &self,
        task_id: &str,
        stream: TaskOutputStream,
        chunk: String,
        thread_id: Option<ThreadId>,
        turn_id: Option<TurnId>,
    ) -> anyhow::Result<()> {
        let dropped_bytes = {
            let mut tasks = self.tasks.lock().await;
            let Some(record) = tasks.get_mut(task_id) else {
                anyhow::bail!("unknown task {task_id:?}");
            };
            record.log.push(stream.clone(), chunk.clone())
        };
        let _ = self
            .processes
            .append_task_output(
                task_id,
                stream.clone(),
                chunk.clone(),
                dropped_bytes,
                thread_id.clone(),
                turn_id.clone(),
            )
            .await;
        self.emit(RoderEvent::TaskOutput(TaskOutput {
            task_id: task_id.to_string(),
            stream,
            chunk,
            dropped_bytes,
            thread_id,
            turn_id,
            timestamp: OffsetDateTime::now_utc(),
        }));
        Ok(())
    }

    async fn partial_result(&self, task_id: &str) -> String {
        let Some((logs, dropped)) = self.logs(task_id).await else {
            return "no task output captured before timeout".to_string();
        };
        if logs.is_empty() {
            return "no task output captured before timeout".to_string();
        }
        let mut text = logs
            .iter()
            .rev()
            .take(3)
            .map(|entry| entry.chunk.trim())
            .collect::<Vec<_>>();
        text.reverse();
        let mut partial = text.join("\n");
        if dropped > 0 {
            partial.push_str(&format!("\n... {dropped} bytes dropped"));
        }
        partial
    }

    pub(super) fn emit(&self, event: RoderEvent) {
        let _ = self.events.send(event);
    }
}

struct RunnerOutputWriter {
    runner: BackgroundRunner,
    task_id: TaskId,
    thread_id: Option<ThreadId>,
    turn_id: Option<TurnId>,
}

#[async_trait::async_trait]
impl TaskOutputWriter for RunnerOutputWriter {
    async fn write(&self, stream: TaskOutputStream, chunk: String) -> anyhow::Result<()> {
        self.runner
            .append_output(
                &self.task_id,
                stream,
                chunk,
                self.thread_id.clone(),
                self.turn_id.clone(),
            )
            .await
    }
}
