use roder_api::remote_runner::{
    RemoteRunnerProvider, RunnerArtifactExportRequest, RunnerCommandRequest, RunnerDestination,
    RunnerFileReadRequest, RunnerFileWriteRequest, RunnerManifest, RunnerPortRequest,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::{HostedRunnerProvider, HostedRunnerSpec};

/// Format a minimal HTTP/1.1 response with `Content-Length` and `Connection: close`.
pub fn format_http_response(status: &str, content_type: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\ncontent-length: {}\r\ncontent-type: {content_type}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// Extract the body section from a raw HTTP/1.1 request capture.
pub fn request_body(request: &str) -> &str {
    request.split("\r\n\r\n").nth(1).unwrap_or_default()
}

pub async fn run_mock_lifecycle_test(spec: HostedRunnerSpec) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let provider_id = spec.provider_id.to_string();
    let server = tokio::spawn(async move {
        for _ in 0..9 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = vec![0_u8; 16384];
            let read = socket.read(&mut buffer).await.unwrap();
            let request = String::from_utf8_lossy(&buffer[..read]);
            let first = request.lines().next().unwrap_or_default();
            let (status, content_type, body) = mock_response(&provider_id, first);
            let response = format_http_response(status, content_type, &body);
            socket.write_all(response.as_bytes()).await.unwrap();
        }
    });

    let provider = HostedRunnerProvider::new(spec.clone());
    assert_eq!(provider.capabilities(), spec.capabilities());
    let session = provider
        .create_session(RunnerDestination {
            id: spec.provider_id.to_string(),
            provider_id: spec.provider_id.to_string(),
            config: serde_json::json!({
                "token": "test-token",
                "base_url": base_url,
            }),
            default_manifest: RunnerManifest::default(),
        })
        .await
        .unwrap();
    let state = session.state();
    assert_eq!(state.provider_id, spec.provider_id);

    let command = session
        .run_command(RunnerCommandRequest {
            command_id: "cmd-1".to_string(),
            program: "echo".to_string(),
            args: vec!["hi".to_string()],
            cwd: None,
            env: Vec::new(),
            timeout_ms: None,
        })
        .await
        .unwrap();
    assert_eq!(command.stdout, "hi\n");

    let read = session
        .read_file(RunnerFileReadRequest {
            path: "README.md".into(),
        })
        .await
        .unwrap();
    assert_eq!(read.contents, b"file contents");

    session
        .write_file(RunnerFileWriteRequest {
            path: "README.md".into(),
            contents: b"new contents".to_vec(),
        })
        .await
        .unwrap();
    let port = session
        .expose_port(RunnerPortRequest {
            port: 3000,
            label: Some("web".to_string()),
        })
        .await
        .unwrap();
    assert_eq!(port.url.as_deref(), Some("https://preview.example"));
    let artifact = session
        .export_artifact(RunnerArtifactExportRequest {
            path: "out/report.txt".into(),
            recursive: false,
        })
        .await
        .unwrap();
    assert_eq!(artifact.artifact_id, "artifact-1");
    assert!(session.snapshot().await.unwrap().is_some());
    assert!(session.cancel_command(&"cmd-1".to_string()).await.unwrap());
    session.close().await.unwrap();
    server.await.unwrap();
}

fn mock_response(provider_id: &str, first_line: &str) -> (&'static str, &'static str, String) {
    if first_line.starts_with("POST /sessions ") {
        return (
            "200 OK",
            "application/json",
            serde_json::json!({ "session_id": format!("{provider_id}-session") }).to_string(),
        );
    }
    if first_line.starts_with("POST /sessions/")
        && first_line.contains("/commands ")
        && !first_line.contains("/commands/")
    {
        return (
            "200 OK",
            "application/json",
            serde_json::json!({
                "command_id": "cmd-1",
                "exit_code": 0,
                "stdout": "hi\n",
                "stderr": "",
            })
            .to_string(),
        );
    }
    if first_line.starts_with("GET /sessions/") && first_line.contains("/files?") {
        return (
            "200 OK",
            "application/octet-stream",
            "file contents".to_string(),
        );
    }
    if first_line.starts_with("PUT /sessions/") && first_line.contains("/files?") {
        return ("204 No Content", "application/json", String::new());
    }
    if first_line.starts_with("POST /sessions/") && first_line.contains("/ports ") {
        return (
            "200 OK",
            "application/json",
            serde_json::json!({ "port": 3000, "url": "https://preview.example" }).to_string(),
        );
    }
    if first_line.starts_with("POST /sessions/") && first_line.contains("/artifacts ") {
        return (
            "200 OK",
            "application/json",
            serde_json::json!({
                "path": "out/report.txt",
                "artifact_id": "artifact-1",
                "url": "https://artifacts.example/report.txt",
                "metadata": {}
            })
            .to_string(),
        );
    }
    if first_line.starts_with("POST /sessions/") && first_line.contains("/snapshots ") {
        return (
            "200 OK",
            "application/json",
            serde_json::json!({
                "snapshot": {
                    "provider_id": provider_id,
                    "snapshot_id": "snap-1",
                    "metadata": {}
                }
            })
            .to_string(),
        );
    }
    if first_line.starts_with("DELETE /sessions/") && first_line.contains("/commands/") {
        return (
            "200 OK",
            "application/json",
            serde_json::json!({ "cancelled": true }).to_string(),
        );
    }
    if first_line.starts_with("DELETE /sessions/") {
        return ("204 No Content", "application/json", String::new());
    }
    (
        "404 Not Found",
        "application/json",
        serde_json::json!({ "error": "missing route" }).to_string(),
    )
}

pub async fn run_live_smoke_if_enabled(spec: HostedRunnerSpec) {
    if std::env::var(spec.live_env).ok().as_deref() != Some("1") {
        eprintln!(
            "set {}=1 to run the live {} runner smoke",
            spec.live_env, spec.provider_id
        );
        return;
    }
    let provider = HostedRunnerProvider::new(spec.clone());
    let session = provider
        .create_session(RunnerDestination {
            id: spec.provider_id.to_string(),
            provider_id: spec.provider_id.to_string(),
            config: serde_json::Value::Null,
            default_manifest: RunnerManifest::default(),
        })
        .await
        .unwrap();
    session.close().await.unwrap();
}
