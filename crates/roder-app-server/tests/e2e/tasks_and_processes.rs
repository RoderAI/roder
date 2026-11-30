use super::*;

async fn wait_for_process_by_task(
    client: &LocalAppClient,
    task_id: &str,
) -> roder_api::processes::ProcessDescriptor {
    for _ in 0..50 {
        let listed: ProcessesListResult = rpc_expect_ok(
            client,
            "processes/list",
            ProcessesListParams {
                include_completed: true,
            },
        )
        .await;
        if let Some(process) = listed
            .processes
            .into_iter()
            .find(|process| process.task_id.as_deref() == Some(task_id))
        {
            return process;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("process for task {task_id} not found");
}

#[tokio::test]
async fn tasks_submit_list_get_and_events_observe_process_task() {
    let workspace =
        std::env::temp_dir().join(format!("roder-app-server-task-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&workspace).unwrap();
    let registry = build_default_registry(DefaultRegistryConfig {
        workspace: Some(workspace.clone()),
        ..isolated_default_registry_config()
    })
    .unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();

    let submitted: TasksSubmitResult = rpc_expect_ok(
        &client,
        "tasks/submit",
        TasksSubmitParams {
            executor_id: "process".to_string(),
            input: serde_json::json!({
                "command": "sh",
                "args": ["-c", "printf task-ok"],
                "cwd": ".",
            }),
            thread_id: None,
            turn_id: None,
            workspace: Some(workspace.display().to_string()),
        },
    )
    .await;
    assert_eq!(submitted.task.executor_id, "process");

    let listed: TasksListResult = request(&client, "tasks/list", None).await;
    assert!(
        listed
            .tasks
            .iter()
            .any(|task| task.task_id == submitted.task.task_id),
        "submitted task missing from list: {:?}",
        listed.tasks
    );

    loop {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if envelope.kind == "task.completed"
            && matches!(&envelope.event, roder_api::events::RoderEvent::TaskCompleted(event) if event.task_id == submitted.task.task_id)
        {
            break;
        }
    }

    let observed: TasksGetResult = rpc_expect_ok(
        &client,
        "tasks/get",
        TasksGetParams {
            task_id: submitted.task.task_id.clone(),
        },
    )
    .await;
    assert_eq!(observed.task.state, TaskState::Completed);
    assert_eq!(
        observed
            .logs
            .iter()
            .map(|entry| entry.chunk.as_str())
            .collect::<String>(),
        "task-ok"
    );
}

#[tokio::test]
async fn processes_list_get_stop_and_subscribe_for_process_task() {
    let workspace =
        std::env::temp_dir().join(format!("roder-app-server-process-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&workspace).unwrap();
    let registry = build_default_registry(DefaultRegistryConfig {
        workspace: Some(workspace.clone()),
        ..isolated_default_registry_config()
    })
    .unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let subscribed: roder_protocol::ProcessesSubscribeResult =
        request(&client, "processes/subscribe", None).await;
    assert!(subscribed.subscribed);
    assert!(
        subscribed
            .event_kinds
            .iter()
            .any(|kind| kind == "process.started")
    );

    let submitted: TasksSubmitResult = rpc_expect_ok(
        &client,
        "tasks/submit",
        TasksSubmitParams {
            executor_id: "process".to_string(),
            input: serde_json::json!({
                "command": "sh",
                "args": ["-c", "printf 'process-ready\n'; sleep 5"],
                "cwd": ".",
            }),
            thread_id: Some("thread-process".to_string()),
            turn_id: Some("turn-process".to_string()),
            workspace: Some(workspace.display().to_string()),
        },
    )
    .await;

    let process = wait_for_process_by_task(&client, &submitted.task.task_id).await;
    assert_eq!(
        process.task_id.as_deref(),
        Some(submitted.task.task_id.as_str())
    );
    assert_eq!(process.thread_id.as_deref(), Some("thread-process"));
    assert!(process.stoppable);

    let detail: ProcessesGetResult = rpc_expect_ok(
        &client,
        "processes/get",
        ProcessesGetParams {
            process_id: process.process_id.clone(),
            output_bytes: Some(4096),
        },
    )
    .await;
    assert_eq!(
        detail.process.as_ref().unwrap().process_id,
        process.process_id
    );
    let mut saw_output = false;
    for _ in 0..50 {
        let detail: ProcessesGetResult = rpc_expect_ok(
            &client,
            "processes/get",
            ProcessesGetParams {
                process_id: process.process_id.clone(),
                output_bytes: Some(4096),
            },
        )
        .await;
        if detail
            .output
            .iter()
            .any(|output| output.chunk.contains("process-ready"))
        {
            saw_output = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(saw_output, "process output tail missing process-ready");

    let stopped: ProcessesStopResult = rpc_expect_ok(
        &client,
        "processes/stop",
        ProcessesStopParams {
            process_id: process.process_id.clone(),
            reason: Some("test stop".to_string()),
        },
    )
    .await;
    assert!(stopped.result.stopped);

    for _ in 0..50 {
        let detail: ProcessesGetResult = rpc_expect_ok(
            &client,
            "processes/get",
            ProcessesGetParams {
                process_id: process.process_id.clone(),
                output_bytes: Some(4096),
            },
        )
        .await;
        if let Some(process) = detail.process.as_ref()
            && matches!(process.state, roder_api::processes::ProcessState::Stopped)
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("process did not stop");
}

#[tokio::test]
async fn processes_stop_all_stops_multiple_running_processes() {
    let workspace = std::env::temp_dir().join(format!(
        "roder-app-server-stop-all-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&workspace).unwrap();
    let registry = build_default_registry(DefaultRegistryConfig {
        workspace: Some(workspace.clone()),
        ..isolated_default_registry_config()
    })
    .unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let first: TasksSubmitResult = rpc_expect_ok(
        &client,
        "tasks/submit",
        TasksSubmitParams {
            executor_id: "process".to_string(),
            input: serde_json::json!({
                "command": "sh",
                "args": ["-c", "sleep 5"],
                "cwd": ".",
            }),
            thread_id: None,
            turn_id: None,
            workspace: Some(workspace.display().to_string()),
        },
    )
    .await;
    let second: TasksSubmitResult = rpc_expect_ok(
        &client,
        "tasks/submit",
        TasksSubmitParams {
            executor_id: "process".to_string(),
            input: serde_json::json!({
                "command": "sh",
                "args": ["-c", "sleep 5"],
                "cwd": ".",
            }),
            thread_id: None,
            turn_id: None,
            workspace: Some(workspace.display().to_string()),
        },
    )
    .await;
    let first_process = wait_for_process_by_task(&client, &first.task.task_id).await;
    let second_process = wait_for_process_by_task(&client, &second.task.task_id).await;

    let stopped: ProcessesStopAllResult = rpc_expect_ok(
        &client,
        "processes/stopAll",
        ProcessesStopAllParams {
            reason: Some("test stop all".to_string()),
        },
    )
    .await;
    assert!(
        stopped
            .results
            .iter()
            .any(|result| { result.process_id == first_process.process_id && result.stopped })
    );
    assert!(
        stopped
            .results
            .iter()
            .any(|result| { result.process_id == second_process.process_id && result.stopped })
    );
}

#[tokio::test]
async fn runtime_drain_stops_registered_background_processes_and_quiesces_tasks() {
    let workspace = std::env::temp_dir().join(format!(
        "roder-runtime-drain-process-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&workspace).unwrap();
    let registry = build_default_registry(DefaultRegistryConfig {
        workspace: Some(workspace.clone()),
        ..isolated_default_registry_config()
    })
    .unwrap();
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = start_server_with(runtime);

    let submitted: TasksSubmitResult = rpc_expect_ok(
        &client,
        "tasks/submit",
        TasksSubmitParams {
            executor_id: "process".to_string(),
            input: serde_json::json!({
                "command": "sh",
                "args": ["-c", "printf 'drain-ready\\n'; sleep 5"],
                "cwd": ".",
            }),
            thread_id: Some("thread-runtime-drain".to_string()),
            turn_id: Some("turn-runtime-drain".to_string()),
            workspace: Some(workspace.display().to_string()),
        },
    )
    .await;
    let process = wait_for_process_by_task(&client, &submitted.task.task_id).await;

    let drained: RuntimeDrainResult = rpc_expect_ok(
        &client,
        "runtime/drain",
        RuntimeDrainParams {
            timeout_ms: Some(1_000),
        },
    )
    .await;

    assert_eq!(drained.status, RuntimeDrainStatus::Clean);
    assert!(
        drained.quiesced_task_ids.contains(&submitted.task.task_id),
        "drain did not capture submitted task: {drained:?}"
    );
    assert!(
        drained.stopped_process_ids.contains(&process.process_id),
        "drain did not request cooperative process stop: {drained:?}"
    );
    assert!(drained.remaining_process_ids.is_empty(), "{drained:?}");

    let stopped: ProcessesGetResult = rpc_expect_ok(
        &client,
        "processes/get",
        ProcessesGetParams {
            process_id: process.process_id.clone(),
            output_bytes: Some(4096),
        },
    )
    .await;
    assert!(matches!(
        stopped.process.as_ref().map(|process| &process.state),
        Some(roder_api::processes::ProcessState::Stopped)
    ));

    let submit_error = rpc_expect_err(
        &client,
        "tasks/submit",
        TasksSubmitParams {
            executor_id: "process".to_string(),
            input: serde_json::json!({
                "command": "sh",
                "args": ["-c", "true"],
                "cwd": ".",
            }),
            thread_id: None,
            turn_id: None,
            workspace: Some(workspace.display().to_string()),
        },
    )
    .await;
    assert!(submit_error.message.contains("quiescing"));

    let _ = std::fs::remove_dir_all(workspace);
}
