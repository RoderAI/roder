use super::*;

pub(crate) fn position(kinds: &[String], kind: &str) -> usize {
    kinds
        .iter()
        .position(|candidate| candidate == kind)
        .unwrap_or_else(|| panic!("missing {kind}: {kinds:?}"))
}

pub(crate) async fn request<T: serde::de::DeserializeOwned>(
    client: &LocalAppClient,
    method: &str,
    params: Option<serde_json::Value>,
) -> T {
    let req = JsonRpcRequest {
        jsonrpc: "2.0".to_string(),
        id: Some(serde_json::json!(method)),
        method: method.to_string(),
        params,
    };
    let res = client.send_request(req).await;
    assert!(
        res.error.is_none(),
        "RPC error for {method}: {:?}",
        res.error
    );
    serde_json::from_value(res.result.unwrap()).unwrap()
}

pub(crate) async fn rpc_expect_ok<T: serde::de::DeserializeOwned>(
    client: &LocalAppClient,
    method: &str,
    params: impl serde::Serialize,
) -> T {
    request(client, method, Some(serde_json::to_value(params).unwrap())).await
}

pub(crate) async fn rpc_expect_err(
    client: &LocalAppClient,
    method: &str,
    params: impl serde::Serialize,
) -> JsonRpcError {
    request_error(client, method, Some(serde_json::to_value(params).unwrap())).await
}

pub(crate) fn start_server() -> (Arc<Runtime>, LocalAppClient) {
    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = LocalAppClient::new(Arc::new(app_server(runtime.clone())));
    (runtime, client)
}

pub(crate) fn start_server_with(runtime: Arc<Runtime>) -> LocalAppClient {
    LocalAppClient::new(Arc::new(app_server(runtime)))
}

/// A registry that keeps its threads, memory and code index in its own
/// folder. Without `data_dir` it would use `RODER_CONFIG_DIR`, which other
/// tests in this process point at temp folders they later delete.
pub(crate) fn isolated_default_registry_config() -> DefaultRegistryConfig {
    let id = uuid::Uuid::new_v4();
    DefaultRegistryConfig {
        thread_dir: Some(std::env::temp_dir().join(format!("roder-app-server-e2e-threads-{id}"))),
        data_dir: Some(std::env::temp_dir().join(format!("roder-app-server-e2e-data-{id}"))),
        ..DefaultRegistryConfig::default()
    }
}

pub(crate) async fn remote_request<T: serde::de::DeserializeOwned>(
    websocket: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
    id: &str,
    method: &str,
    params: Option<serde_json::Value>,
) -> T {
    websocket
        .send(Message::Text(
            serde_json::to_string(&JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!(id)),
                method: method.to_string(),
                params,
            })
            .unwrap()
            .into(),
        ))
        .await
        .unwrap();
    // The stream interleaves server-pushed notification frames with
    // responses; take the frame whose id echoes this request.
    loop {
        let message = websocket
            .next()
            .await
            .unwrap_or_else(|| panic!("websocket closed before {method} ({id}) response"))
            .unwrap_or_else(|err| panic!("websocket error during {method} ({id}): {err}"));
        let Message::Text(text) = message else {
            continue;
        };
        let Ok(response) = serde_json::from_str::<roder_protocol::JsonRpcResponse>(&text) else {
            continue;
        };
        if response.id != Some(serde_json::json!(id)) {
            continue;
        }
        assert!(response.error.is_none(), "{:?}", response.error);
        return serde_json::from_value(response.result.unwrap()).unwrap();
    }
}

pub(crate) async fn request_error(
    client: &LocalAppClient,
    method: &str,
    params: Option<serde_json::Value>,
) -> JsonRpcError {
    let req = JsonRpcRequest {
        jsonrpc: "2.0".to_string(),
        id: Some(serde_json::json!(method)),
        method: method.to_string(),
        params,
    };
    client
        .send_request(req)
        .await
        .error
        .unwrap_or_else(|| panic!("expected RPC error for {method}"))
}

pub(crate) fn text_input(text: &str) -> Vec<TurnInputItem> {
    vec![TurnInputItem {
        kind: "text".to_string(),
        text: Some(text.to_string()),
        path: None,
        image_url: None,
    }]
}

pub(crate) struct EnvVarGuard {
    key: &'static str,
    previous: Option<std::ffi::OsString>,
}

impl EnvVarGuard {
    pub(crate) fn set(key: &'static str, value: impl AsRef<std::ffi::OsStr>) -> Self {
        let previous = std::env::var_os(key);
        unsafe {
            std::env::set_var(key, value);
        }
        Self { key, previous }
    }

    pub(crate) fn remove(key: &'static str) -> Self {
        let previous = std::env::var_os(key);
        unsafe {
            std::env::remove_var(key);
        }
        Self { key, previous }
    }
}

/// Hide the machine's own provider credentials (env and user config) so
/// tests that assert "not authenticated" don't depend on who runs them.
pub(crate) fn without_provider_credentials(config_dir: &std::path::Path) -> Vec<EnvVarGuard> {
    let mut guards = vec![EnvVarGuard::set("RODER_CONFIG_DIR", config_dir)];
    for key in [
        "GEMINI_API_KEY",
        "GEMINI_API_TOKEN",
        "GOOGLE_API_KEY",
        "CURSOR_API_KEY",
        "RODER_CURSOR_API_KEY",
        "CURSOR_ACCESS_TOKEN",
        "CURSOR_AUTH_TOKEN",
        "OPENROUTER_API_KEY",
        "RODER_OPENROUTER_API_KEY",
    ] {
        guards.push(EnvVarGuard::remove(key));
    }
    guards
}

impl Drop for EnvVarGuard {
    fn drop(&mut self) {
        unsafe {
            if let Some(value) = &self.previous {
                std::env::set_var(self.key, value);
            } else {
                std::env::remove_var(self.key);
            }
        }
    }
}

pub(crate) async fn start_thread(client: &LocalAppClient) -> ThreadStartResult {
    let cwd = test_cwd();
    let workspace = create_workspace_for_path(client, std::path::Path::new(&cwd)).await;
    rpc_expect_ok(
        client,
        "thread/start",
        ThreadStartParams {
            selection: None,
            model: None,
            model_provider: None,
            reasoning: None,
            workspace_id: workspace.workspace_id,
            root_id: Some(workspace.root_id),
            cwd: Some(cwd),
            tool_allowlist: None,
            service_tier: None,
            developer_instructions: None,
            external_tools: None,
            mcp_auth_token: None,
            runner: None,
            ephemeral: false,
        },
    )
    .await
}

pub(crate) fn test_cwd() -> String {
    std::env::current_dir().unwrap().display().to_string()
}

pub(crate) async fn start_turn(
    client: &LocalAppClient,
    thread_id: &str,
    text: &str,
) -> TurnStartResult {
    rpc_expect_ok(
        client,
        "turn/start",
        TurnStartParams {
            thread_id: thread_id.to_string(),
            input: text_input(text),
            prompt: None,
            service_tier: None,
            supports_a2ui: false,
            developer_context: None,
            mcp_auth_token: None,
            model_provider: None,
            model: None,
            reasoning: None,
            policy_mode: None,
            task_ledger_required: false,
        },
    )
    .await
}

pub(crate) async fn wait_for_recorded_request(engine: &TaskCallingEngine) -> AgentInferenceRequest {
    for _ in 0..20 {
        if let Some(request) = engine.requests.lock().await.first().cloned() {
            return request;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for recorded inference request");
}

pub(crate) async fn wait_for_image_recorded_request(
    engine: &ImageRecordingEngine,
) -> AgentInferenceRequest {
    for _ in 0..20 {
        if let Some(request) = engine.requests.lock().await.first().cloned() {
            return request;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for recorded image inference request");
}

pub(crate) async fn wait_for_event(
    events: &mut roder_api::events::EventReceiver,
    thread_id: &str,
    kind: &str,
) -> roder_api::events::EventEnvelope {
    loop {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if envelope.thread_id.as_deref() == Some(thread_id) && envelope.kind == kind {
            return envelope;
        }
    }
}

pub(crate) async fn wait_for_global_event(
    events: &mut roder_api::events::EventReceiver,
    kind: &str,
) -> roder_api::events::EventEnvelope {
    loop {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if envelope.kind == kind {
            return envelope;
        }
    }
}

pub(crate) async fn wait_for_notification(
    notifications: &mut tokio::sync::broadcast::Receiver<roder_protocol::JsonRpcNotification>,
    method: &str,
    thread_id: Option<&str>,
) -> roder_protocol::JsonRpcNotification {
    loop {
        let notification = tokio::time::timeout(Duration::from_secs(2), notifications.recv())
            .await
            .unwrap()
            .unwrap();
        if notification.method != method {
            continue;
        }
        if let Some(thread_id) = thread_id {
            let notification_thread_id = notification
                .params
                .get("threadId")
                .and_then(serde_json::Value::as_str)
                .or_else(|| {
                    notification
                        .params
                        .get("thread")
                        .and_then(|thread| thread.get("id"))
                        .and_then(serde_json::Value::as_str)
                });
            if notification_thread_id != Some(thread_id) {
                continue;
            }
        }
        return notification;
    }
}

pub(crate) fn app_server(runtime: Arc<Runtime>) -> AppServer {
    app_server_with_feature_config(runtime, AppServerFeatureConfig::default())
}

pub(crate) fn app_server_with_feature_config(
    runtime: Arc<Runtime>,
    feature_config: AppServerFeatureConfig,
) -> AppServer {
    let feature_config = if feature_config.workspace_registry_path.is_some() {
        feature_config
    } else {
        feature_config.with_workspace_registry_path(isolated_workspace_registry_path())
    };
    AppServer::with_feature_config(runtime, feature_config)
}

pub(crate) fn isolated_workspace_registry_path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "roder-app-server-e2e-workspaces-{}.json",
        uuid::Uuid::new_v4()
    ))
}

pub(crate) struct TestWorkspaceRef {
    pub(crate) workspace_id: String,
    pub(crate) root_id: String,
}

pub(crate) struct WorkspaceFilesFixture {
    pub(crate) root: std::path::PathBuf,
    pub(crate) client: LocalAppClient,
    pub(crate) notifications: tokio::sync::broadcast::Receiver<roder_protocol::JsonRpcNotification>,
    pub(crate) workspace_id: String,
    pub(crate) root_id: String,
}

impl Drop for WorkspaceFilesFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub(crate) fn workspace_files_temp_root(prefix: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "roder-workspace-files-{prefix}-{}",
        uuid::Uuid::new_v4()
    ))
}

pub(crate) async fn workspace_files_fixture(
    root: std::path::PathBuf,
    name: &str,
) -> WorkspaceFilesFixture {
    let (_, client) = start_server();
    let notifications = client.subscribe_notifications();
    let created: roder_protocol::WorkspaceCreateResult = request(
        &client,
        "workspace/create",
        Some(serde_json::json!({
            "name": name,
            "roots": [{ "path": root.display().to_string(), "name": "repo" }]
        })),
    )
    .await;

    WorkspaceFilesFixture {
        root,
        client,
        notifications,
        workspace_id: created.workspace.id,
        root_id: created.workspace.default_root_id,
    }
}

pub(crate) async fn create_workspace_for_path(
    client: &LocalAppClient,
    path: &std::path::Path,
) -> TestWorkspaceRef {
    let result: roder_protocol::WorkspaceCreateResult = request(
        client,
        "workspace/create",
        Some(serde_json::json!({
            "roots": [{ "path": path.display().to_string() }]
        })),
    )
    .await;
    TestWorkspaceRef {
        workspace_id: result.workspace.id,
        root_id: result.workspace.default_root_id,
    }
}

pub(crate) fn external_tool_runtime(config: RuntimeConfig) -> Arc<Runtime> {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.thread_store_factory(Arc::new(RecordingThreadStoreFactory::default()));
    Arc::new(Runtime::new(builder.build().unwrap(), config).unwrap())
}
