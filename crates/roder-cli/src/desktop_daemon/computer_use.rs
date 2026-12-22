//! macOS privacy grants as the project daemon sees them. The daemon outlives
//! its window, so it can keep running without a grant that Flash already has.
use super::{Endpoint, RemoteAppClient, connect, lock, project_state_dir};
use anyhow::{Context, Result, ensure};
use roder_protocol::{JsonRpcRequest, JsonRpcResponse};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn CGPreflightScreenCaptureAccess() -> bool;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Permissions {
    pub accessibility: bool,
    pub screen_recording: bool,
}

impl Permissions {
    /// Read this process's grants. Neither call prompts.
    pub fn current() -> Self {
        // Both take no arguments and are safe to call from any thread.
        unsafe {
            Self {
                accessibility: AXIsProcessTrusted(),
                screen_recording: CGPreflightScreenCaptureAccess(),
            }
        }
    }

    pub fn ready(self) -> bool {
        self.accessibility && self.screen_recording
    }
}

/// Whether the shared config opts in to controlling this Mac.
pub fn enabled() -> bool {
    roder_config::load_config()
        .ok()
        .and_then(|cfg| cfg.cua)
        .is_some_and(|cua| cua.enabled && cua.backend == roder_config::cua::CuaBackend::LocalMacos)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restart {
    Stopped,
    /// Work is running, or the daemon predates this check.
    NeedsConfirmation,
}

pub struct Server {
    client: RemoteAppClient,
    endpoint: Endpoint,
    dir: PathBuf,
}

impl Server {
    pub async fn attach(project: &Path, backend: &str) -> Result<Self> {
        ensure!(
            Path::new(backend).file_name().is_some_and(|n| n == backend),
            "Invalid backend"
        );
        let dir = project_state_dir(project)?.join(backend);
        let (client, endpoint) = connect(&dir).await?;
        Ok(Self {
            client,
            endpoint,
            dir,
        })
    }

    async fn request(&self, method: &str) -> JsonRpcResponse {
        self.client
            .request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(method.into()),
                method: method.into(),
                params: None,
            })
            .await
    }

    /// `None` means a daemon from before this method was added.
    pub async fn permissions(&self) -> Result<Option<Permissions>> {
        optional(self.request("desktop/permissions").await)
    }

    /// Stop the daemon so the next attach starts one with current grants.
    /// Without `force`, only an idle daemon stops.
    pub async fn restart(&self, force: bool) -> Result<Restart> {
        if force {
            // The live, certificate-pinned connection proves the endpoint is
            // current, so its PID still belongs to this daemon.
            let status = tokio::process::Command::new("/bin/kill")
                .args(["-TERM", &self.endpoint.pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await?;
            ensure!(status.success(), "Could not stop the project server");
        } else if optional(self.request("desktop/restart").await)? != Some(true) {
            return Ok(Restart::NeedsConfirmation);
        }
        let owner = lock(&self.dir.join("daemon.lock"))?;
        tokio::time::timeout(Duration::from_secs(20), async {
            while owner.try_lock().is_err() {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .context("The project server did not stop")?;
        Ok(Restart::Stopped)
    }
}

fn optional<T: serde::de::DeserializeOwned>(response: JsonRpcResponse) -> Result<Option<T>> {
    if response.error.as_ref().is_some_and(|e| e.code == -32601) {
        return Ok(None);
    }
    crate::decode_response(response).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use roder_protocol::JsonRpcError;

    #[test]
    fn older_servers_are_distinct_from_failures_and_missing_grants() {
        let response = |result, code: Option<i32>| JsonRpcResponse {
            jsonrpc: "2.0".into(),
            id: None,
            result,
            error: code.map(|code| JsonRpcError {
                code,
                message: "failed".into(),
                data: None,
            }),
        };
        let missing = Permissions {
            accessibility: true,
            screen_recording: false,
        };
        let json = serde_json::json!({"accessibility":true,"screenRecording":false});
        assert_eq!(
            optional::<Permissions>(response(Some(json), None)).unwrap(),
            Some(missing)
        );
        assert!(!missing.ready());
        assert!(
            optional::<Permissions>(response(None, Some(-32601)))
                .unwrap()
                .is_none()
        );
        assert!(optional::<Permissions>(response(None, Some(-32000))).is_err());
    }
}
