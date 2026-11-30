use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, bail};
use roder_api::remote_runner::RunnerCommandRequest;
use roder_ext_runner_hosted_common::config::{http_to_ws_url, shell_quote};
use serde::{Deserialize, Serialize};

use super::{Sprite, SpritesClient};
use crate::config::SpritesAppServerConfig;
use crate::filesystem::normalize_workspace_path;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct SpriteService {
    pub name: String,
    pub cmd: String,
    #[serde(default)]
    pub args: serde_json::Value,
    #[serde(default)]
    pub needs: serde_json::Value,
    #[serde(default)]
    pub http_port: Option<u16>,
    #[serde(default)]
    pub state: Option<SpriteServiceState>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct SpriteServiceState {
    pub status: String,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub started_at: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct SpritesAppServerDeployment {
    pub service_name: String,
    pub port: u16,
    pub workspace_path: Option<String>,
    pub sprite_url: Option<String>,
    pub health_url: Option<String>,
    pub connect_url: Option<String>,
    pub websocket_url: Option<String>,
    pub proxy_url: String,
    pub token_env: String,
    pub auth_schemes: Vec<String>,
    pub subprotocols: Vec<String>,
    pub status: Option<String>,
}

impl SpritesClient {
    pub async fn deploy_app_server(
        &self,
        sprite: &Sprite,
        app_server: &SpritesAppServerConfig,
    ) -> anyhow::Result<SpritesAppServerDeployment> {
        self.install_roder_binary(&sprite.name, app_server).await?;
        self.ensure_app_server_workspace(&sprite.name, app_server)
            .await?;
        let token = std::env::var(&app_server.auth_token_env).with_context(|| {
            format!(
                "{} is required for sprites app_server bootstrap",
                app_server.auth_token_env
            )
        })?;
        if token.trim().is_empty() {
            bail!("{} is empty", app_server.auth_token_env);
        }
        let mut env = app_server.env.clone();
        env.insert(app_server.auth_token_env.clone(), token);
        for name in &app_server.env_passthrough {
            if env.contains_key(name) {
                continue;
            }
            if let Ok(value) = std::env::var(name)
                && !value.trim().is_empty()
            {
                env.insert(name.clone(), value);
            }
        }
        let service = self
            .put_app_server_service(&sprite.name, app_server, &env)
            .await?;
        let started = if is_service_running(&service) {
            service
        } else {
            let refreshed = if app_server.restart {
                self.restart_service(&sprite.name, &app_server.service_name)
                    .await?;
                self.get_service(&sprite.name, &app_server.service_name)
                    .await
                    .ok()
            } else {
                self.start_service(&sprite.name, &app_server.service_name)
                    .await?;
                self.get_service(&sprite.name, &app_server.service_name)
                    .await
                    .ok()
            };
            refreshed.unwrap_or(service)
        };
        let websocket_url = sprite.url.as_deref().map(http_to_ws_url);
        Ok(SpritesAppServerDeployment {
            service_name: app_server.service_name.clone(),
            port: app_server.port,
            workspace_path: app_server.workspace_path.clone(),
            sprite_url: sprite.url.clone(),
            health_url: sprite
                .url
                .as_ref()
                .map(|url| format!("{}/readyz", url.trim_end_matches('/'))),
            connect_url: websocket_url.clone(),
            websocket_url,
            proxy_url: http_to_ws_url(&self.sprite_url(&sprite.name, "/proxy")),
            token_env: app_server.auth_token_env.clone(),
            auth_schemes: vec![
                "authorization_bearer".to_string(),
                "websocket_subprotocol_bearer".to_string(),
            ],
            subprotocols: vec![
                "roder.remote.v1".to_string(),
                format!("bearer.env:{}", app_server.auth_token_env),
            ],
            status: started.state.map(|state| state.status),
        })
    }

    async fn install_roder_binary(
        &self,
        sprite_name: &str,
        app_server: &SpritesAppServerConfig,
    ) -> anyhow::Result<()> {
        if let Some(path) = &app_server.local_binary_path {
            let contents = tokio::fs::read(path)
                .await
                .with_context(|| format!("read local roder binary {path}"))?;
            self.write_file_bytes(sprite_name, &app_server.remote_binary_path, contents)
                .await?;
            self.run_install_shell(
                sprite_name,
                format!("chmod 0755 {}", shell_quote(&app_server.remote_binary_path)),
            )
            .await?;
            return Ok(());
        }
        self.run_install_shell(sprite_name, remote_roder_install_script(app_server))
            .await
    }

    async fn ensure_app_server_workspace(
        &self,
        sprite_name: &str,
        app_server: &SpritesAppServerConfig,
    ) -> anyhow::Result<()> {
        let Some(workspace_path) = app_server.workspace_path.as_deref() else {
            return Ok(());
        };
        let workspace_path = normalize_workspace_path(Path::new(workspace_path))
            .context("normalize sprites app_server workspace_path")?;
        self.write_file_bytes(
            sprite_name,
            &format!("{workspace_path}/.roder-workspace-ready"),
            Vec::new(),
        )
        .await
    }

    pub(super) async fn run_install_shell(
        &self,
        sprite_name: &str,
        script: String,
    ) -> anyhow::Result<()> {
        let result = self
            .run_command(
                sprite_name,
                RunnerCommandRequest {
                    command_id: "sprites-app-server-bootstrap".to_string(),
                    program: "sh".to_string(),
                    args: vec!["-lc".to_string(), script],
                    cwd: None,
                    env: Vec::new(),
                    timeout_ms: None,
                },
            )
            .await?;
        if result.exit_code != Some(0) {
            bail!(
                "sprites app-server bootstrap failed: {}{}",
                result.stdout,
                result.stderr
            );
        }
        Ok(())
    }

    async fn put_app_server_service(
        &self,
        sprite_name: &str,
        app_server: &SpritesAppServerConfig,
        env: &BTreeMap<String, String>,
    ) -> anyhow::Result<SpriteService> {
        let mut args = vec![
            "app-server".to_string(),
            "--remote".to_string(),
            "--listen".to_string(),
            format!("ws://0.0.0.0:{}", app_server.port),
            "--auth-token".to_string(),
            format!("env:{}", app_server.auth_token_env),
            "--print-qr=false".to_string(),
            "--config-dir".to_string(),
            app_server.config_dir.clone(),
        ];
        for origin in &app_server.allowed_origins {
            args.push("--allowed-origin".to_string());
            args.push(origin.clone());
        }
        let service_dir = self.app_server_service_dir(app_server)?;
        let service_cmd = self.app_server_service_cmd(app_server);
        let response = self
            .http
            .put(self.service_url(sprite_name, &app_server.service_name, ""))
            .bearer_auth(&self.config.token)
            .json(&serde_json::json!({
                "cmd": service_cmd,
                "args": args,
                "env": env,
                "dir": service_dir,
                "needs": [],
                "http_port": app_server.port,
            }))
            .send()
            .await
            .context("create sprites app-server service")?;
        self.decode_empty(response, "create app-server service")
            .await?;
        self.get_service(sprite_name, &app_server.service_name)
            .await
    }

    fn app_server_service_dir(
        &self,
        app_server: &SpritesAppServerConfig,
    ) -> anyhow::Result<String> {
        let Some(workspace_path) = app_server.workspace_path.as_deref() else {
            return Ok(self.config.working_dir.clone());
        };
        let workspace_path = normalize_workspace_path(Path::new(workspace_path))
            .context("normalize sprites app_server workspace_path")?;
        Ok(format!("{}/{}", self.config.working_dir, workspace_path))
    }

    fn app_server_service_cmd(&self, app_server: &SpritesAppServerConfig) -> String {
        if app_server.remote_binary_path.starts_with('/') {
            app_server.remote_binary_path.clone()
        } else {
            format!(
                "{}/{}",
                self.config.working_dir,
                app_server.remote_binary_path.trim_start_matches("./")
            )
        }
    }

    pub async fn get_service(
        &self,
        sprite_name: &str,
        service_name: &str,
    ) -> anyhow::Result<SpriteService> {
        let response = self
            .http
            .get(self.service_url(sprite_name, service_name, ""))
            .bearer_auth(&self.config.token)
            .send()
            .await
            .context("get sprites service")?;
        self.decode_json(response, "get service").await
    }

    async fn start_service(&self, sprite_name: &str, service_name: &str) -> anyhow::Result<()> {
        let response = self
            .http
            .post(self.service_url(sprite_name, service_name, "/start?duration=2s"))
            .bearer_auth(&self.config.token)
            .send()
            .await
            .context("start sprites app-server service")?;
        self.decode_ndjson_for_errors(response, "start app-server service")
            .await?;
        Ok(())
    }

    async fn restart_service(&self, sprite_name: &str, service_name: &str) -> anyhow::Result<()> {
        let response = self
            .http
            .post(self.service_url(sprite_name, service_name, "/restart?duration=2s"))
            .bearer_auth(&self.config.token)
            .send()
            .await
            .context("restart sprites app-server service")?;
        self.decode_ndjson_for_errors(response, "restart app-server service")
            .await?;
        Ok(())
    }

    fn service_url(&self, sprite_name: &str, service_name: &str, path: &str) -> String {
        format!(
            "{}/v1/sprites/{}/services/{}{}",
            self.config.base_url,
            urlencoding::encode(sprite_name),
            urlencoding::encode(service_name),
            path
        )
    }
}

fn is_service_running(service: &SpriteService) -> bool {
    service.state.as_ref().map(|state| state.status.as_str()) == Some("running")
}

fn remote_roder_install_script(app_server: &SpritesAppServerConfig) -> String {
    let base_url = shell_quote(app_server.download_base_url.trim_end_matches('/'));
    let binary_name = shell_quote(&app_server.binary_name);
    let remote_path = shell_quote(&app_server.remote_binary_path);
    format!(
        r#"set -eu
base_url={base_url}
binary_name={binary_name}
remote_path={remote_path}
arch="$(uname -m)"
case "$arch" in
  x86_64|amd64) arch_part="x86_64" ;;
  aarch64|arm64) arch_part="aarch64" ;;
  *) echo "unsupported architecture: $arch" >&2; exit 1 ;;
esac
target="${{arch_part}}-unknown-linux-gnu"
artifact="${{binary_name}}-${{target}}"
mkdir -p "$(dirname "$remote_path")"
tmp_dir="$(mktemp -d)"
cleanup() {{
  rm -rf "$tmp_dir"
}}
trap cleanup EXIT INT TERM
download() {{
  url="$1"
  out="$2"
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL --retry 3 --retry-delay 1 "$url" -o "$out"
  elif command -v wget >/dev/null 2>&1; then
    wget -q "$url" -O "$out"
  else
    echo "curl or wget is required" >&2
    exit 1
  fi
}}
download "${{base_url}}/${{artifact}}" "${{tmp_dir}}/${{artifact}}"
download "${{base_url}}/${{artifact}}.sha256" "${{tmp_dir}}/${{artifact}}.sha256"
(
  cd "$tmp_dir"
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum -c "${{artifact}}.sha256"
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 -c "${{artifact}}.sha256"
  else
    echo "sha256sum or shasum is required" >&2
    exit 1
  fi
)
mv "${{tmp_dir}}/${{artifact}}" "$remote_path"
chmod 0755 "$remote_path"
"#
    )
}
