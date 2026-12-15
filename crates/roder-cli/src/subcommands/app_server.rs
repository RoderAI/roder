use std::path::PathBuf;
use std::sync::Arc;

use roder_app_server::{AppServer, AppServerFeatureConfig};
use roder_protocol::{JsonRpcError, JsonRpcRequest, JsonRpcResponse};
use tokio::io::{AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader, BufWriter};
use tokio::sync::mpsc;

use crate::RODER_STACK_SIZE;
use crate::args::{
    CliOptions, parse_cli_options, resolve_effective_backend_and_model, selected_agent_backend,
};
use crate::bootstrap::build_runtime_with_config;
use crate::sdk_schema;

#[derive(Debug, Clone)]
pub(crate) struct AppServerOptions {
    pub(crate) listen: String,
    pub(crate) remote: bool,
    pub(crate) auth_token: Option<String>,
    pub(crate) remote_token_ttl: Option<time::Duration>,
    pub(crate) allowed_origins: Vec<String>,
    pub(crate) print_qr: bool,
    pub(crate) enable_automations: Option<bool>,
    pub(crate) automation_server_id: Option<String>,
    pub(crate) automation_server_role: Option<String>,
    pub(crate) automation_store: Option<PathBuf>,
    pub(crate) cli_options: CliOptions,
}

pub(crate) fn run_app_server_on_large_stack(args: Vec<String>) -> anyhow::Result<()> {
    std::thread::Builder::new()
        .name("roder-app-server".to_string())
        .stack_size(RODER_STACK_SIZE)
        .spawn(move || {
            // Multi-thread, not current-thread: providers that bridge a
            // synchronous callback back into async work call
            // `tokio::task::block_in_place`, which panics outright on a
            // current-thread runtime (`roder-ext-claude-code` does this for
            // every tool call it routes through Roder's executor). The TUI
            // entry point is already multi-thread; this keeps the app-server
            // able to host the same providers.
            tokio::runtime::Builder::new_multi_thread()
                .thread_stack_size(RODER_STACK_SIZE)
                .enable_all()
                .build()
                .expect("app-server tokio runtime")
                .block_on(run_app_server(&args))
        })?
        .join()
        .map_err(|panic| anyhow::anyhow!("app-server thread panicked: {panic:?}"))?
}

pub(crate) fn parse_app_server_options(args: &[String]) -> anyhow::Result<AppServerOptions> {
    let mut listen = "stdio://".to_string();
    let mut remote = false;
    let mut auth_token = None;
    let mut remote_token_ttl = None;
    let mut allowed_origins = Vec::new();
    let mut print_qr = true;
    let mut enable_automations = None;
    let mut automation_server_id = None;
    let mut automation_server_role = None;
    let mut automation_store = None;
    let mut passthrough = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--remote" => {
                remote = true;
                if listen == "stdio://" {
                    listen = "ws://0.0.0.0:0".to_string();
                }
            }
            "--listen" => {
                let Some(value) = args.get(i + 1) else {
                    anyhow::bail!("--listen requires a value");
                };
                listen = value.clone();
                i += 1;
            }
            arg if arg.starts_with("--listen=") => {
                listen = arg["--listen=".len()..].to_string();
            }
            "--auth-token" => {
                let Some(value) = args.get(i + 1) else {
                    anyhow::bail!("--auth-token requires a value");
                };
                auth_token = Some(resolve_auth_token_arg(value)?);
                i += 1;
            }
            arg if arg.starts_with("--auth-token=") => {
                auth_token = Some(resolve_auth_token_arg(&arg["--auth-token=".len()..])?);
            }
            "--remote-token-ttl" => {
                let Some(value) = args.get(i + 1) else {
                    anyhow::bail!("--remote-token-ttl requires seconds");
                };
                remote_token_ttl = Some(parse_remote_token_ttl(value)?);
                i += 1;
            }
            arg if arg.starts_with("--remote-token-ttl=") => {
                remote_token_ttl =
                    Some(parse_remote_token_ttl(&arg["--remote-token-ttl=".len()..])?);
            }
            "--allowed-origin" => {
                let Some(value) = args.get(i + 1) else {
                    anyhow::bail!("--allowed-origin requires a value");
                };
                allowed_origins.push(value.clone());
                i += 1;
            }
            arg if arg.starts_with("--allowed-origin=") => {
                allowed_origins.push(arg["--allowed-origin=".len()..].to_string());
            }
            "--print-qr=false" => {
                print_qr = false;
            }
            "--print-qr=true" => {
                print_qr = true;
            }
            "--enable-automations" => {
                enable_automations = Some(true);
            }
            "--disable-automations" => {
                enable_automations = Some(false);
            }
            "--automation-server-id" => {
                let Some(value) = args.get(i + 1) else {
                    anyhow::bail!("--automation-server-id requires a value");
                };
                automation_server_id = Some(value.clone());
                i += 1;
            }
            arg if arg.starts_with("--automation-server-id=") => {
                automation_server_id = Some(arg["--automation-server-id=".len()..].to_string());
            }
            "--automation-server-role" => {
                let Some(value) = args.get(i + 1) else {
                    anyhow::bail!("--automation-server-role requires a value");
                };
                automation_server_role = Some(value.clone());
                i += 1;
            }
            arg if arg.starts_with("--automation-server-role=") => {
                automation_server_role = Some(arg["--automation-server-role=".len()..].to_string());
            }
            "--automation-store" => {
                let Some(value) = args.get(i + 1) else {
                    anyhow::bail!("--automation-store requires a value");
                };
                automation_store = Some(PathBuf::from(value));
                i += 1;
            }
            arg if arg.starts_with("--automation-store=") => {
                automation_store = Some(PathBuf::from(&arg["--automation-store=".len()..]));
            }
            other => passthrough.push(other.to_string()),
        }
        i += 1;
    }

    Ok(AppServerOptions {
        listen,
        remote,
        auth_token,
        remote_token_ttl,
        allowed_origins,
        print_qr,
        enable_automations,
        automation_server_id,
        automation_server_role,
        automation_store,
        cli_options: parse_cli_options(&passthrough)?,
    })
}

async fn run_app_server(args: &[String]) -> anyhow::Result<()> {
    if matches!(args.first().map(String::as_str), Some("schema")) {
        return sdk_schema::run_app_server_schema_cli(&args[1..]);
    }

    if args.first().is_some_and(|arg| arg == "--ssh-attach") {
        return crate::desktop_daemon::ssh::serve(&args[1..]).await;
    }
    if args.first().is_some_and(|arg| arg == "--daemon") {
        return crate::desktop_daemon::serve(&args[1..], crate::desktop_daemon::Frontend::Flash)
            .await;
    }
    if args.first().is_some_and(|arg| arg == "--tui-daemon") {
        return crate::desktop_daemon::serve(&args[1..], crate::desktop_daemon::Frontend::Terminal)
            .await;
    }
    let mut options = parse_app_server_options(args)?;
    if options.listen != "stdio://" && !options.remote {
        anyhow::bail!(
            "unsupported app-server listen address {:?}; only stdio:// is currently supported",
            options.listen
        );
    }

    let cfg = roder_config::load_config()?;
    resolve_effective_backend_and_model(&mut options.cli_options, &cfg)?;
    let backend = selected_agent_backend(options.cli_options.backend)?;
    let (runtime, _) = build_runtime_with_config(options.cli_options.clone(), cfg).await?;
    let feature_config = resolve_app_server_feature_config(&options)?;
    let mut server =
        AppServer::with_feature_config(runtime, feature_config).with_user_config_persistence();
    if let Some(backend) = backend {
        server = server.with_agent_backend(backend);
    }
    let app_server = Arc::new(server);
    if options.remote {
        let token = match options.auth_token {
            Some(token) => roder_app_server::remote::RemoteToken::new(token)?,
            None => roder_app_server::remote::generate_remote_token_from_os()?,
        };
        let handle = roder_app_server::remote::listen_remote_websocket(
            app_server,
            roder_app_server::remote::RemoteServerOptions {
                listen: options.listen,
                token,
                token_ttl: options.remote_token_ttl,
                allowed_origins: options.allowed_origins,
                print_qr: options.print_qr,
                workspace: std::env::current_dir()
                    .ok()
                    .map(|path| path.display().to_string()),
            },
        )
        .await?;
        eprintln!(
            "{}",
            render_remote_app_server_start(&handle, options.print_qr, |handle| {
                roder_app_server::remote::render_terminal_pairing(handle)
            })
        );
        std::future::pending::<()>().await;
        return Ok(());
    }
    run_stdio_app_server(app_server).await
}

fn resolve_app_server_feature_config(
    options: &AppServerOptions,
) -> anyhow::Result<AppServerFeatureConfig> {
    let mut features = resolve_local_app_server_feature_config()?;
    apply_app_server_automation_overrides(&mut features, options)?;
    Ok(features)
}

pub(crate) fn resolve_local_app_server_feature_config() -> anyhow::Result<AppServerFeatureConfig> {
    let cfg = roder_config::load_config()?;
    let mut features = AppServerFeatureConfig::from_config(cfg.app_server.as_ref());
    features.lifecycle =
        roder_config::resolve_lifecycle_config(cfg.lifecycle.as_ref(), cfg.tui.as_ref());
    Ok(features)
}

pub(crate) fn apply_app_server_automation_overrides(
    features: &mut AppServerFeatureConfig,
    options: &AppServerOptions,
) -> anyhow::Result<()> {
    if let Some(enabled) = options.enable_automations {
        features.automations.enabled = enabled;
    }
    if let Some(server_id) = options.automation_server_id.as_ref() {
        if server_id.trim().is_empty() {
            anyhow::bail!("--automation-server-id cannot be empty");
        }
        features.automations.server_id = server_id.clone();
    }
    if let Some(server_role) = options.automation_server_role.as_ref() {
        if server_role.trim().is_empty() {
            anyhow::bail!("--automation-server-role cannot be empty");
        }
        features.automations.server_role = server_role.clone();
    }
    if let Some(store) = options.automation_store.as_ref() {
        features.automations.store_path = store.clone();
    }
    Ok(())
}

pub(crate) fn render_remote_app_server_start(
    handle: &roder_app_server::remote::RemoteServerHandle,
    print_qr: bool,
    render_pairing: impl FnOnce(&roder_app_server::remote::RemoteServerHandle) -> String,
) -> String {
    if print_qr {
        render_pairing(handle)
    } else {
        format!(
            "Remote app-server listening at {}; token {}",
            handle.listen_addr, handle.token_preview
        )
    }
}

fn resolve_auth_token_arg(value: &str) -> anyhow::Result<String> {
    if let Some(env_name) = value.strip_prefix("env:") {
        let token = std::env::var(env_name)
            .map_err(|_| anyhow::anyhow!("--auth-token env:{env_name} is not set"))?;
        if token.trim().is_empty() {
            anyhow::bail!("--auth-token env:{env_name} is empty");
        }
        Ok(token)
    } else {
        if value.trim().is_empty() {
            anyhow::bail!("--auth-token cannot be empty");
        }
        Ok(value.to_string())
    }
}

fn parse_remote_token_ttl(value: &str) -> anyhow::Result<time::Duration> {
    let seconds = value
        .parse::<i64>()
        .map_err(|_| anyhow::anyhow!("--remote-token-ttl requires a positive second count"))?;
    if seconds <= 0 {
        anyhow::bail!("--remote-token-ttl requires a positive second count");
    }
    Ok(time::Duration::seconds(seconds))
}

const STDOUT_BUF_CAPACITY: usize = 64 * 1024;
const STDOUT_FLUSH_THRESHOLD_BYTES: usize = 32 * 1024;

pub(crate) async fn pump_ndjson_stdout<W: AsyncWrite + Unpin>(
    mut rx: mpsc::UnboundedReceiver<serde_json::Value>,
    writer: W,
) -> anyhow::Result<()> {
    let mut out = BufWriter::with_capacity(STDOUT_BUF_CAPACITY, writer);
    let mut pending_bytes = 0usize;
    while let Some(first) = rx.recv().await {
        let mut message = first;
        loop {
            let line = serde_json::to_string(&message)?;
            out.write_all(line.as_bytes()).await?;
            out.write_all(b"\n").await?;
            pending_bytes += line.len() + 1;
            if pending_bytes >= STDOUT_FLUSH_THRESHOLD_BYTES {
                out.flush().await?;
                pending_bytes = 0;
            }
            match rx.try_recv() {
                Ok(next) => message = next,
                Err(_) => break,
            }
        }
        if pending_bytes > 0 {
            out.flush().await?;
            pending_bytes = 0;
        }
    }
    out.flush().await?;
    Ok(())
}

async fn run_stdio_app_server(app_server: Arc<AppServer>) -> anyhow::Result<()> {
    let (tx, rx) = mpsc::unbounded_channel::<serde_json::Value>();
    let writer = tokio::spawn(pump_ndjson_stdout(rx, tokio::io::stdout()));

    let mut notifications = app_server.subscribe_notifications();
    let notification_tx = tx.clone();
    let notification_writer = tokio::spawn(async move {
        while let Ok(notification) = notifications.recv().await {
            if notification_tx
                .send(serde_json::to_value(notification)?)
                .is_err()
            {
                break;
            }
        }
        anyhow::Ok(())
    });

    let stdin = BufReader::new(tokio::io::stdin());
    let mut lines = stdin.lines();
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<JsonRpcRequest>(&line) {
            Ok(request) => app_server.handle_request(request).await,
            Err(err) => JsonRpcResponse {
                jsonrpc: "2.0".to_string(),
                id: None,
                result: None,
                error: Some(JsonRpcError {
                    code: -32700,
                    message: format!("Parse error: {err}"),
                    data: None,
                }),
            },
        };
        if tx.send(serde_json::to_value(response)?).is_err() {
            break;
        }
    }
    drop(tx);
    notification_writer.abort();
    app_server.shutdown_terminal_backends().await?;
    writer.await??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::pump_ndjson_stdout;
    use serde_json::json;
    use std::io;
    use std::pin::Pin;
    use std::task::{Context, Poll};
    use tokio::io::AsyncWrite;
    use tokio::sync::mpsc;

    #[derive(Default)]
    struct CountingWriter {
        bytes: Vec<u8>,
        flush_count: usize,
    }

    impl AsyncWrite for CountingWriter {
        fn poll_write(
            mut self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<io::Result<usize>> {
            self.bytes.extend_from_slice(buf);
            Poll::Ready(Ok(buf.len()))
        }

        fn poll_flush(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            self.flush_count += 1;
            Poll::Ready(Ok(()))
        }

        fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    #[tokio::test]
    async fn pump_ndjson_stdout_coalesces_batches_and_flushes_at_32k_threshold() {
        // 1) Coalescing: 8 small queued messages flush in 1 drain flush (+ 1 EOF flush = 2),
        // rather than 8+ per-message flushes.
        let (tx, rx) = mpsc::unbounded_channel();
        for id in 1..=8 {
            tx.send(json!({ "id": id, "method": "turn/delta", "text": "hello" }))
                .unwrap();
        }
        drop(tx);

        let mut writer = CountingWriter::default();
        pump_ndjson_stdout(rx, &mut writer).await.unwrap();
        let text = String::from_utf8(writer.bytes).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 8);
        assert_eq!(writer.flush_count, 2);

        // 2) Threshold: 20KB + 20KB crosses 32 KiB inside the batch (flush 1), followed by
        // a 3rd small item flushed at batch end (flush 2) and EOF (flush 3).
        let (tx2, rx2) = mpsc::unbounded_channel();
        tx2.send(json!({ "id": 1, "data": "x".repeat(20_000) }))
            .unwrap();
        tx2.send(json!({ "id": 2, "data": "y".repeat(20_000) }))
            .unwrap();
        tx2.send(json!({ "id": 3, "data": "tail" })).unwrap();
        drop(tx2);

        let mut writer2 = CountingWriter::default();
        pump_ndjson_stdout(rx2, &mut writer2).await.unwrap();
        let text2 = String::from_utf8(writer2.bytes).unwrap();
        assert_eq!(text2.lines().count(), 3);
        assert_eq!(writer2.flush_count, 3);
    }
}
