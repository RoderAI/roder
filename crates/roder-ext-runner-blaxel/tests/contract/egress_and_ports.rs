use roder_api::remote_runner::{RemoteRunnerProvider, RunnerDestination, RunnerManifest};
use roder_ext_runner_blaxel::config::{TOKEN_ENV, WORKSPACE_ENV};
use roder_ext_runner_blaxel::{BlaxelConfig, BlaxelRunnerProvider, PROVIDER_ID};

use crate::fake_server::FakeBlaxelServer;
use crate::{ENV_LOCK, clear_env, request_json_body};

#[tokio::test]
async fn dedicated_egress_is_created_and_survives_detach_and_rejoin() {
    let _guard = ENV_LOCK.lock().await;
    clear_env();
    unsafe {
        std::env::set_var(TOKEN_ENV, "test-token");
    }
    let server = FakeBlaxelServer::start().await;
    let provider = BlaxelRunnerProvider::default();
    let destination = RunnerDestination {
        id: "egress".into(),
        provider_id: PROVIDER_ID.into(),
        default_manifest: RunnerManifest::default(),
        config: serde_json::json!({"token":"test-token", "base_url":server.base_url(),
            "region":"us-was-1", "workspace":"test-workspace", "egress_gateway":"egress-gateway-1", "cleanup":"keep"}),
    };
    let session = provider.create_session(destination).await.unwrap();
    let state = session.detach().await.unwrap();
    assert_eq!(state.metadata["egress_gateway"], "egress-gateway-1");
    assert_eq!(state.metadata["egress_workspace"], "test-workspace");
    let rejoined = provider.rejoin_session(state.clone()).await.unwrap();
    assert_eq!(
        rejoined.state().metadata["egress_gateway"],
        "egress-gateway-1"
    );
    let request = server
        .requests()
        .into_iter()
        .find(|request| request.starts_with("POST /sandboxes?"))
        .unwrap();
    let body = request_json_body(&request);
    assert_eq!(
        body["spec"]["network"],
        serde_json::json!({"egress":{"mode":"dedicated","gateway":"egress-gateway-1"}})
    );
    let mut relocated = state.clone();
    relocated.metadata["workspace"] = serde_json::json!("other-workspace");
    assert!(provider.rejoin_session(relocated).await.is_err());
    let mut wrong = state;
    wrong.metadata["egress_gateway"] = serde_json::json!("egress-gateway-2");
    assert!(provider.rejoin_session(wrong).await.is_err());
    clear_env();
}

#[tokio::test]
async fn dedicated_egress_cannot_reuse_an_existing_shared_sandbox() {
    let _guard = ENV_LOCK.lock().await;
    clear_env();
    unsafe {
        std::env::set_var(TOKEN_ENV, "test-token");
    }
    let server = FakeBlaxelServer::start().await;
    let provider = BlaxelRunnerProvider::default();
    let mut destination = RunnerDestination {
        id: "shared-first".into(),
        provider_id: PROVIDER_ID.into(),
        default_manifest: RunnerManifest::default(),
        config: serde_json::json!({"token":"test-token", "base_url":server.base_url(),
            "sandbox_name":"same-sandbox", "region":"us-was-1", "workspace":"test-workspace", "cleanup":"keep"}),
    };
    provider.create_session(destination.clone()).await.unwrap();
    destination.config["egress_gateway"] = serde_json::json!("egress-gateway-1");
    assert!(provider.create_session(destination).await.is_err());
    assert!(!server.has_process_request());
    clear_env();
}

#[tokio::test]
async fn dedicated_egress_rejects_missing_regions_and_invalid_gateways() {
    let _guard = ENV_LOCK.lock().await;
    clear_env();
    unsafe {
        std::env::set_var(TOKEN_ENV, "test-token");
        std::env::set_var(WORKSPACE_ENV, "test-workspace");
    }
    for config in [
        serde_json::json!({"egress_gateway":"egress-gateway-1"}),
        serde_json::json!({"egress_gateway":"egress-gateway-1", "region":"auto"}),
        serde_json::json!({"egress_gateway":"../another-gateway", "region":"us-was-1"}),
        serde_json::json!({"egress_gateway":42, "region":"us-was-1"}),
    ] {
        let destination = RunnerDestination {
            id: "invalid-egress".into(),
            provider_id: PROVIDER_ID.into(),
            default_manifest: RunnerManifest::default(),
            config,
        };
        let error = BlaxelConfig::from_destination(&destination).unwrap_err();
        assert!(error.to_string().contains("egress"), "{error}");
    }
    let valid = RunnerDestination {
        id: "valid-egress".into(),
        provider_id: PROVIDER_ID.into(),
        default_manifest: RunnerManifest::default(),
        config: serde_json::json!({"region":"us-was-1","egress_gateway":"egress-gateway-1"}),
    };
    assert!(BlaxelConfig::from_destination(&valid).is_ok());
    clear_env();
}

#[tokio::test]
async fn additional_ports_are_created_before_workload_operations_and_survive_rejoin() {
    let _guard = ENV_LOCK.lock().await;
    clear_env();
    unsafe {
        std::env::set_var(TOKEN_ENV, "test-token");
    }
    let server = FakeBlaxelServer::start().await;
    let ports =
        serde_json::json!([{ "name": "verify-control", "target": 4319, "protocol": "HTTP" }]);
    let provider = BlaxelRunnerProvider::default();
    let session = provider
        .create_session(RunnerDestination {
            id: "ports".into(),
            provider_id: PROVIDER_ID.into(),
            config: serde_json::json!({
                "token": "test-token", "base_url": server.base_url(),
                "ports": ports, "standby_after": "5m", "cleanup": "delete-on-close"
            }),
            default_manifest: RunnerManifest::default(),
        })
        .await
        .unwrap();
    let requests = server.requests();
    let creation = request_json_body(&requests[0]);
    assert!(requests[0].starts_with("POST /sandboxes?createIfNotExist=true "));
    assert_eq!(creation["spec"]["runtime"]["ports"], ports);
    assert!(!requests.iter().any(|r| r.starts_with("PUT /sandboxes/")));
    let state = session.state();
    assert_eq!(state.metadata["ports"], ports);
    let rejoined = provider.rejoin_session(state.clone()).await.unwrap();
    assert_eq!(rejoined.state().metadata["ports"], ports);
    assert_eq!(BlaxelConfig::from_state(&state).unwrap().ports.len(), 1);
    rejoined.close().await.unwrap();
    clear_env();
}

#[tokio::test]
async fn invalid_ports_are_rejected_before_sandbox_creation() {
    let _guard = ENV_LOCK.lock().await;
    clear_env();
    let server = FakeBlaxelServer::start().await;
    let result = BlaxelRunnerProvider::default()
        .create_session(RunnerDestination {
            id: "invalid-ports".into(),
            provider_id: PROVIDER_ID.into(),
            config: serde_json::json!({ "token": "test-token", "base_url": server.base_url(),
            "ports": [{ "target": 0, "protocol": "HTTP" }] }),
            default_manifest: RunnerManifest::default(),
        })
        .await;
    assert!(result.is_err());
    assert!(server.requests().is_empty());
}
