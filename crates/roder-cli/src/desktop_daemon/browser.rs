//! Keep the browser pairing credential off the recorded chat transport.
use super::{RemoteAppClient, connect, project_state_dir};
use anyhow::{Result, ensure};
use roder_protocol::{ChromeStatus, JsonRpcRequest};
use serde::Deserialize;
use std::path::Path;

pub struct Browser(RemoteAppClient);

impl Browser {
    pub async fn attach(project: &Path, backend: &str) -> Result<Self> {
        ensure!(
            Path::new(backend).file_name().is_some_and(|n| n == backend),
            "Invalid backend"
        );
        Ok(Self(
            connect(&project_state_dir(project)?.join(backend)).await?.0,
        ))
    }

    pub async fn status(&self, enable: bool) -> Result<ChromeStatus> {
        let method = if enable {
            "chrome/enable"
        } else {
            "chrome/status"
        };
        crate::decode_response(
            self.0
                .request(JsonRpcRequest {
                    jsonrpc: "2.0".into(),
                    id: Some(method.into()),
                    method: method.into(),
                    params: enable.then(|| serde_json::json!({})),
                })
                .await,
        )
    }

    pub async fn pair_url(&self) -> Result<String> {
        #[derive(Deserialize)]
        struct Started {
            #[serde(rename = "pairUrl")]
            url: String,
        }
        let response = self
            .0
            .request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some("pair".into()),
                method: "desktop/pairing".into(),
                params: Some(serde_json::json!({"action":"start"})),
            })
            .await;
        let started: Started = crate::decode_response(response)?;
        Ok(started.url)
    }
}
