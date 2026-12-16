use super::*;

#[tokio::test]
async fn remote_websocket_requires_auth_and_serves_thread_turn_flow() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let mut events = runtime.subscribe_events();
    let app_server = Arc::new(app_server(runtime));
    let token = RemoteToken::new("remote-secret-token".to_string()).unwrap();
    let handle = listen_remote_websocket(
        app_server,
        RemoteServerOptions {
            listen: "ws://127.0.0.1:0".to_string(),
            token,
            token_ttl: None,
            allowed_origins: Vec::new(),
            print_qr: false,
            workspace: Some("/tmp/roder".to_string()),
        },
    )
    .await
    .unwrap();
    let started = wait_for_global_event(&mut events, "remote/serverStarted").await;
    assert!(
        !serde_json::to_string(&started.event)
            .unwrap()
            .contains("remote-secret-token")
    );
    let url = format!("ws://{}", handle.listen_addr);

    let rejected = tokio_tungstenite::connect_async(&url).await;
    assert!(rejected.is_err());
    let auth_failed = wait_for_global_event(&mut events, "remote/authFailed").await;
    assert!(
        !serde_json::to_string(&auth_failed.event)
            .unwrap()
            .contains("remote-secret-token")
    );

    // A valid bearer is accepted regardless of Origin (see the
    // `remote_auth_accepts_valid_bearer_from_any_origin` unit test); browser
    // pages cannot set the Authorization header, so Origin-bearing requests
    // with a valid token are app clients (e.g. Obsidian), not CSWSH. The main
    // session below therefore carries an Origin header end to end.
    let mut request = url.clone().into_client_request().unwrap();
    request.headers_mut().insert(
        "Authorization",
        "Bearer remote-secret-token".parse().unwrap(),
    );
    request
        .headers_mut()
        .insert("Origin", "https://client.example".parse().unwrap());
    let (mut websocket, _) = tokio_tungstenite::connect_async(request)
        .await
        .expect("valid bearer with Origin header connects");
    let connected = wait_for_global_event(&mut events, "remote/clientConnected").await;
    assert_eq!(connected.source, roder_api::events::EventSource::AppServer);
    websocket
        .send(Message::Text(
            serde_json::to_string(&JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("init")),
                method: "initialize".to_string(),
                params: None,
            })
            .unwrap()
            .into(),
        ))
        .await
        .unwrap();
    let result = loop {
        let message = websocket.next().await.unwrap().unwrap();
        let Message::Text(text) = message else {
            continue;
        };
        let Ok(response) = serde_json::from_str::<roder_protocol::JsonRpcResponse>(&text) else {
            continue;
        };
        if response.id != Some(serde_json::json!("init")) {
            continue;
        }
        assert!(response.error.is_none(), "{:?}", response.error);
        break response.result.unwrap();
    };
    assert_eq!(
        result
            .get("remote")
            .and_then(|remote| remote.get("authenticated"))
            .and_then(serde_json::Value::as_bool),
        Some(true)
    );
    let remote_workspace: serde_json::Value = remote_request(
        &mut websocket,
        "workspace-create",
        "workspace/create",
        Some(serde_json::json!({
            "roots": [{ "path": "/tmp" }]
        })),
    )
    .await;

    let started: ThreadStartResult = remote_request(
        &mut websocket,
        "thread-start",
        "thread/start",
        Some(serde_json::json!({
            "model": "mock",
            "modelProvider": PROVIDER_MOCK,
            "workspaceId": remote_workspace["workspace"]["id"],
            "rootId": remote_workspace["workspace"]["defaultRootId"],
            "ephemeral": false
        })),
    )
    .await;
    let thread_id = started.thread.id.clone();

    let turn: TurnStartResult = remote_request(
        &mut websocket,
        "turn-start",
        "turn/start",
        Some(serde_json::json!({
            "threadId": thread_id,
            "input": [{ "type": "text", "text": "hello remote" }]
        })),
    )
    .await;
    assert!(!turn.turn_id.is_empty());

    let mut saw_completed = false;
    for _ in 0..20 {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if envelope.thread_id.as_deref() == Some(&started.thread.id)
            && envelope.kind == "turn.completed"
        {
            saw_completed = true;
            break;
        }
    }
    assert!(saw_completed, "remote turn did not complete");

    let read: ThreadReadResult = remote_request(
        &mut websocket,
        "thread-read",
        "thread/read",
        Some(serde_json::json!({
            "threadId": started.thread.id,
            "includeTurns": true
        })),
    )
    .await;
    let thread = read.thread.expect("remote thread/read returns thread");
    assert_eq!(thread.id, started.thread.id);

    drop(websocket);
    let _ = wait_for_global_event(&mut events, "remote/clientDisconnected").await;
}

#[tokio::test]
async fn remote_server_controller_stop_emits_stopped_event() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let mut events = runtime.subscribe_events();
    let app_server = Arc::new(app_server(runtime));
    let token = RemoteToken::new("remote-secret-token".to_string()).unwrap();

    let controller = listen_remote_websocket_controller(
        app_server,
        RemoteServerOptions {
            listen: "ws://127.0.0.1:0".to_string(),
            token,
            token_ttl: None,
            allowed_origins: Vec::new(),
            print_qr: false,
            workspace: Some("/tmp/roder".to_string()),
        },
    )
    .await
    .unwrap();
    let listen_addr = controller.handle().listen_addr.to_string();

    let started = wait_for_global_event(&mut events, "remote/serverStarted").await;
    assert_eq!(started.source, roder_api::events::EventSource::AppServer);

    let mut request = format!("ws://{listen_addr}").into_client_request().unwrap();
    request.headers_mut().insert(
        "Authorization",
        "Bearer remote-secret-token".parse().unwrap(),
    );
    let (mut socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    wait_for_global_event(&mut events, "remote/clientConnected").await;
    controller.stop().await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while let Some(Ok(message)) = socket.next().await {
            if message.is_close() {
                break;
            }
        }
    })
    .await
    .expect("stop must close an already authenticated socket");
    assert!(tokio::net::TcpStream::connect(&listen_addr).await.is_err());

    let stopped = wait_for_global_event(&mut events, "remote/serverStopped").await;
    assert_eq!(stopped.source, roder_api::events::EventSource::AppServer);
    assert!(
        serde_json::to_string(&stopped.event)
            .unwrap()
            .contains(&listen_addr)
    );
}

#[tokio::test]
async fn remote_health_endpoints_do_not_require_auth() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let app_server = Arc::new(app_server(runtime));
    let token = RemoteToken::new("remote-secret-token".to_string()).unwrap();

    let controller = listen_remote_websocket_controller(
        app_server,
        RemoteServerOptions {
            listen: "ws://127.0.0.1:0".to_string(),
            token,
            token_ttl: None,
            allowed_origins: Vec::new(),
            print_qr: false,
            workspace: Some("/tmp/roder".to_string()),
        },
    )
    .await
    .unwrap();

    for path in ["/readyz", "/healthz"] {
        let mut stream = TcpStream::connect(controller.handle().listen_addr)
            .await
            .unwrap();
        stream
            .write_all(format!("GET {path} HTTP/1.1\r\nHost: roder\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut buffer = [0_u8; 512];
        let bytes_read = stream.read(&mut buffer).await.unwrap();
        let response = String::from_utf8_lossy(&buffer[..bytes_read]);

        assert!(
            response.starts_with("HTTP/1.1 200 OK"),
            "unexpected {path} response: {response:?}"
        );
        assert!(response.ends_with("\r\n\r\nok\n"));
    }

    controller.stop().await.unwrap();
}
