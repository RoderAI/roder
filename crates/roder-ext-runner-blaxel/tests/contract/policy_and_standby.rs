use roder_api::remote_runner::{
    RemoteRunnerProvider, RunnerDestination, RunnerFileReadRequest, RunnerFileWriteRequest,
    RunnerManifest,
};
use roder_ext_runner_blaxel::config::TOKEN_ENV;
use roder_ext_runner_blaxel::{BlaxelRunnerProvider, PROVIDER_ID};

use crate::fake_server::FakeBlaxelServer;
use crate::{ENV_LOCK, clear_env, request_json_body};

#[tokio::test]
async fn lifecycle_is_created_and_reconciled_with_a_sanitized_update_document() {
    let _guard = ENV_LOCK.lock().await;
    clear_env();
    unsafe {
        std::env::set_var(TOKEN_ENV, "test-token");
    }
    let server = FakeBlaxelServer::start().await;
    let provider = BlaxelRunnerProvider::default();
    let session = provider
        .create_session(RunnerDestination {
            id: "lifecycle-policy".to_string(),
            provider_id: PROVIDER_ID.to_string(),
            config: serde_json::json!({
                "base_url": server.base_url(),
                "image": "example/image:current",
                "memory": 8192,
                "region": "eu-lon-1",
                "ttl": "30d",
                "lifecycle": {
                    "expiration_policies": [{ "type": "ttl-idle", "value": "7d" }]
                }
            }),
            default_manifest: RunnerManifest::default(),
        })
        .await
        .unwrap();

    let requests = server.requests();
    let create = requests
        .iter()
        .find(|request| request.starts_with("POST /sandboxes?"))
        .expect("sandbox create request");
    let create_body = request_json_body(create);
    assert_eq!(
        create_body["spec"]["runtime"]["image"],
        "example/image:current"
    );
    assert_eq!(create_body["spec"]["runtime"]["memory"], 8192);
    assert_eq!(create_body["spec"]["runtime"]["ttl"], "30d");
    assert_eq!(create_body["spec"]["region"], "eu-lon-1");
    assert_eq!(
        create_body["spec"]["lifecycle"],
        serde_json::json!({
            "expirationPolicies": [{
                "action": "delete",
                "type": "ttl-idle",
                "value": "7d"
            }]
        })
    );

    let update = requests
        .iter()
        .find(|request| request.starts_with("PUT /sandboxes/roder-lifecycle-policy "))
        .expect("lifecycle update request");
    let update_body = request_json_body(update);
    assert_eq!(
        update_body["spec"], create_body["spec"],
        "lifecycle reconciliation must preserve the complete writable spec"
    );
    assert_eq!(
        update_body["metadata"],
        serde_json::json!({
            "name": "roder-lifecycle-policy",
            "displayName": "Sandbox roder-lifecycle-policy",
            "externalId": "lifecycle-policy",
            "labels": { "test": "contract" }
        })
    );
    assert_eq!(update_body.as_object().unwrap().len(), 2);
    for read_only in ["events", "expiresIn", "lastUsedAt", "state", "status"] {
        assert!(update_body.get(read_only).is_none(), "included {read_only}");
    }
    for read_only in ["plan", "url", "workspace"] {
        assert!(
            update_body["metadata"].get(read_only).is_none(),
            "included metadata.{read_only}"
        );
    }

    let state = session.state();
    assert_eq!(state.metadata["ttl"], "30d");
    assert_eq!(
        state.metadata["lifecycle"]["expiration_policies"][0]["type"],
        "ttl-idle"
    );
    session.close().await.unwrap();
    clear_env();
}

#[tokio::test]
async fn rejoin_reconciles_mutable_lifecycle_without_replacing_the_sandbox() {
    let _guard = ENV_LOCK.lock().await;
    clear_env();
    unsafe {
        std::env::set_var(TOKEN_ENV, "test-token");
    }
    let server = FakeBlaxelServer::start().await;
    let provider = BlaxelRunnerProvider::default();
    let session = provider
        .create_session(RunnerDestination {
            id: "mutable-lifecycle".to_string(),
            provider_id: PROVIDER_ID.to_string(),
            config: serde_json::json!({
                "base_url": server.base_url(),
                "working_dir": "/home/user/roder"
            }),
            default_manifest: RunnerManifest::default(),
        })
        .await
        .unwrap();
    session
        .write_file(RunnerFileWriteRequest {
            path: "uncommitted.txt".into(),
            contents: b"preserve this checkout".to_vec(),
        })
        .await
        .unwrap();
    let mut state = session.detach().await.unwrap();
    state.metadata["lifecycle"] = serde_json::json!({
        "expiration_policies": [{ "type": "ttl-idle", "value": "7d" }]
    });
    drop(session);

    let rejoined = provider.rejoin_session(state).await.unwrap();
    assert_eq!(rejoined.state().session_id, "roder-mutable-lifecycle");
    let preserved = rejoined
        .read_file(RunnerFileReadRequest {
            path: "uncommitted.txt".into(),
        })
        .await
        .unwrap();
    assert_eq!(preserved.contents, b"preserve this checkout");

    let requests = server.requests();
    assert_eq!(
        requests
            .iter()
            .filter(|request| request.starts_with("POST /sandboxes?"))
            .count(),
        1,
        "rejoin must not create a new sandbox generation"
    );
    let update = requests
        .iter()
        .find(|request| request.starts_with("PUT /sandboxes/roder-mutable-lifecycle "))
        .expect("rejoin lifecycle update request");
    let update_body = request_json_body(update);
    assert_eq!(
        update_body["spec"]["lifecycle"]["expirationPolicies"][0]["value"],
        "7d"
    );
    rejoined.close().await.unwrap();
    clear_env();
}

#[tokio::test]
async fn standby_grace_is_bounded_and_kept_across_back_to_back_operations() {
    let _guard = ENV_LOCK.lock().await;
    clear_env();
    unsafe {
        std::env::set_var(TOKEN_ENV, "test-token");
    }
    let server = FakeBlaxelServer::start().await;
    let provider = BlaxelRunnerProvider::default();
    let session = provider
        .create_session(RunnerDestination {
            id: "standby-grace".to_string(),
            provider_id: PROVIDER_ID.to_string(),
            config: serde_json::json!({
                "base_url": server.base_url(),
                "standby_after": "300s",
                "working_dir": "/home/user/roder"
            }),
            default_manifest: RunnerManifest::default(),
        })
        .await
        .unwrap();
    assert_eq!(session.state().metadata["standby_after"], "300s");

    let missing = session
        .read_file(RunnerFileReadRequest {
            path: "missing.txt".into(),
        })
        .await
        .unwrap_err();
    assert!(
        missing.to_string().contains("read file failed"),
        "native error was replaced: {missing:#}"
    );
    session
        .write_file(RunnerFileWriteRequest {
            path: "present.txt".into(),
            contents: b"present".to_vec(),
        })
        .await
        .unwrap();
    session
        .read_file(RunnerFileReadRequest {
            path: "present.txt".into(),
        })
        .await
        .unwrap();
    session.pause().await.unwrap();

    let requests = server.requests();
    let grace_bodies: Vec<serde_json::Value> = requests
        .iter()
        .filter(|request| request.starts_with("POST /process "))
        .map(|request| request_json_body(request))
        .filter(|body: &serde_json::Value| {
            body["name"]
                .as_str()
                .is_some_and(|name| name.starts_with("roder-standby-grace-"))
        })
        .collect();
    // Create starts the lease; the failed read, write and read that follow
    // within a quarter of its duration keep it rather than replacing it.
    assert_eq!(
        grace_bodies.len(),
        1,
        "back-to-back operations should keep the fresh grace lease"
    );
    let names: std::collections::HashSet<_> = grace_bodies
        .iter()
        .map(|body| body["name"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), grace_bodies.len());
    for body in &grace_bodies {
        assert_eq!(body["command"], "sleep 300");
        assert_eq!(body["waitForCompletion"], false);
        assert_eq!(body["keepAlive"], true);
        assert_eq!(body["timeout"], 300);
        assert_eq!(body["restartOnFailure"], false);
    }
    assert_eq!(
        requests
            .iter()
            .filter(|request| {
                request.starts_with("DELETE /process/roder-standby-grace-")
                    && request.contains("/kill HTTP/1.1")
            })
            .count(),
        1,
        "the one grace lease should be stopped on pause"
    );

    session.close().await.unwrap();
    clear_env();
}
