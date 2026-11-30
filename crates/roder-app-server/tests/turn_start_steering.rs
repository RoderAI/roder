#[path = "turn_start_steering/support.rs"]
mod support;

use std::sync::Arc;

use roder_api::catalog::PROVIDER_MOCK;
use roder_api::extension::ExtensionRegistryBuilder;
use roder_api::transcript::TranscriptItem;
use roder_app_server::{AppServer, LocalAppClient};
use roder_core::{Runtime, RuntimeConfig};
use support::{
    BlockingEchoContributor, MetadataDroppingThreadStoreFactory, ToolThenFinalEngine,
    create_workspace_for_current_dir, start_thread, start_turn, wait_for_event,
};
use tokio::sync::{Mutex, Notify};

#[tokio::test]
async fn turn_start_uses_protocol_thread_workspace_when_snapshot_metadata_missing() {
    let engine = Arc::new(ToolThenFinalEngine {
        requests: Mutex::new(Vec::new()),
    });
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine.clone());
    let store = Arc::new(MetadataDroppingThreadStoreFactory::default());
    builder.thread_store_factory(store.clone());
    let runtime =
        Arc::new(Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap());
    let client = LocalAppClient::new(Arc::new(AppServer::new(runtime)));
    let workspace_ref = create_workspace_for_current_dir(&client).await;

    let started = start_thread(&client, workspace_ref, Some("mock"), Some(PROVIDER_MOCK)).await;

    // The thread can lose its backing metadata after the server has established
    // its own protocol mapping. Reproduce that state after thread/start succeeds.
    store
        .snapshots
        .lock()
        .await
        .get_mut(&started.thread.id)
        .unwrap()
        .metadata = None;

    let turn = start_turn(&client, &started.thread.id, "hello").await;
    assert!(!turn.turn_id.is_empty());
}

#[tokio::test]
async fn turn_start_during_active_tool_call_steers_same_turn_after_tool_result() {
    let engine = Arc::new(ToolThenFinalEngine {
        requests: Mutex::new(Vec::new()),
    });
    let release_tool = Arc::new(Notify::new());
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine.clone());
    builder.tool_contributor(Arc::new(BlockingEchoContributor {
        release: Arc::clone(&release_tool),
    }));
    let runtime =
        Arc::new(Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap());
    let client = LocalAppClient::new(Arc::new(AppServer::new(runtime)));
    let mut events = client.subscribe_events();
    let workspace_ref = create_workspace_for_current_dir(&client).await;

    let thread = start_thread(&client, workspace_ref, None, None).await;
    let started = start_turn(&client, &thread.thread.id, "run the tool").await;

    wait_for_event(&mut events, &thread.thread.id, "tool.call_requested").await;

    let steered = start_turn(&client, &thread.thread.id, "use this extra constraint").await;

    release_tool.notify_one();
    wait_for_event(&mut events, &thread.thread.id, "turn.completed").await;

    assert_eq!(
        steered.turn_id, started.turn_id,
        "turn/start submitted during an active turn should steer the active turn"
    );

    let requests = engine.requests.lock().await;
    assert_eq!(
        requests.len(),
        2,
        "steering should continue the same tool loop instead of starting another inference"
    );
    let tool_result_index = requests[1]
        .transcript
        .iter()
        .position(|item| {
            matches!(
                item,
                TranscriptItem::ToolResult(result)
                    if result.id == "call_blocking_echo" && result.result == "from tool"
            )
        })
        .expect("follow-up request should include the tool result");
    let steer_index = requests[1]
        .transcript
        .iter()
        .position(|item| {
            matches!(
                item,
                TranscriptItem::UserMessage(message)
                    if message.text == "use this extra constraint"
            )
        })
        .expect("follow-up request should include the steered user message");
    assert!(
        tool_result_index < steer_index,
        "steer message must be inserted after the tool result: {:?}",
        requests[1].transcript
    );
}
