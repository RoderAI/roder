use super::*;

#[test]
fn remote_runner_types_round_trip_json() {
    let destination = RunnerDestination {
        id: "local".to_string(),
        provider_id: "unix-local".to_string(),
        config: serde_json::json!({ "root": "." }),
        default_manifest: RunnerManifest {
            entries: vec![RunnerManifestEntry {
                source: "src".into(),
                target: "workspace/src".into(),
                writable: true,
            }],
            mounts: vec![RunnerMount {
                name: "cache".to_string(),
                path: ".cache".into(),
                read_only: false,
                intent: RunnerMountIntent::default(),
            }],
        },
    };

    let encoded = serde_json::to_value(&destination).unwrap();
    let decoded: RunnerDestination = serde_json::from_value(encoded).unwrap();

    assert_eq!(decoded, destination);
}

#[test]
fn capabilities_round_trip_includes_lifecycle_flags() {
    let capabilities = RunnerCapabilities {
        command_exec: true,
        file_read: true,
        file_write: true,
        port_preview: true,
        snapshots: false,
        cancellation: true,
        artifact_export: false,
        mounts: RunnerMountCapabilities::default(),
        pausable: true,
        detachable: true,
    };
    let encoded = serde_json::to_value(&capabilities).unwrap();
    let decoded: RunnerCapabilities = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded, capabilities);
    assert!(decoded.pausable);
    assert!(decoded.detachable);

    // Older payloads without the lifecycle flags default to false.
    let legacy: RunnerCapabilities = serde_json::from_value(serde_json::json!({
        "command_exec": true,
        "file_read": true,
        "file_write": true,
        "port_preview": false,
        "snapshots": false,
        "cancellation": false
    }))
    .unwrap();
    assert!(!legacy.pausable);
    assert!(!legacy.detachable);
}

#[test]
fn command_and_port_operations_are_protocol_safe() {
    let command = RunnerCommandRequest {
        command_id: "cmd-1".to_string(),
        program: "sh".to_string(),
        args: vec!["-lc".to_string(), "echo hi".to_string()],
        cwd: Some("workspace".into()),
        env: vec![("RUST_LOG".to_string(), "info".to_string())],
        timeout_ms: None,
    };
    let port = RunnerPortResult {
        port: 3000,
        url: Some("https://preview.example".to_string()),
    };

    assert_eq!(
        serde_json::from_value::<RunnerCommandRequest>(serde_json::to_value(&command).unwrap())
            .unwrap(),
        command
    );
    assert_eq!(
        serde_json::from_value::<RunnerPortResult>(serde_json::to_value(&port).unwrap()).unwrap(),
        port
    );
}

#[test]
fn mount_and_artifact_operations_are_protocol_safe() {
    let mount = RunnerMount {
        name: "dataset".to_string(),
        path: "mnt/dataset".into(),
        read_only: true,
        intent: RunnerMountIntent {
            kind: RunnerMountKind::R2,
            uri: "r2://bucket/prefix".to_string(),
            credentials: Some(RunnerSecretRef {
                id: "r2-readonly".to_string(),
            }),
        },
    };
    let artifact = RunnerArtifactExportResult {
        path: "out/report.json".into(),
        artifact_id: "artifact-1".to_string(),
        url: Some("https://artifacts.example/report.json".to_string()),
        metadata: serde_json::json!({ "size": 128 }),
    };

    assert_eq!(
        serde_json::from_value::<RunnerMount>(serde_json::to_value(&mount).unwrap()).unwrap(),
        mount
    );
    assert_eq!(
        serde_json::from_value::<RunnerArtifactExportResult>(
            serde_json::to_value(&artifact).unwrap()
        )
        .unwrap(),
        artifact
    );
}
