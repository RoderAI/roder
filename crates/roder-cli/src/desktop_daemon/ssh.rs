use super::*;
use roder_app_server::remote_client_stdio::{self, SshCommand};
use roder_protocol::JsonRpcRequest;

/// SSH destinations accept an OpenSSH alias or [user@]host, optionally followed
/// by :/absolute/workspace. ssh:// also accepts a port and a workspace path.
fn parse_destination(value: &str) -> Result<(String, Option<u16>, Option<String>)> {
    let value = value.trim();
    anyhow::ensure!(
        !value.chars().any(char::is_control),
        "Invalid control character in SSH destination"
    );
    let address = value.strip_prefix("ssh://").unwrap_or(value);
    let (authority, path) = match address.split_once('/') {
        Some((authority, path)) => (authority.trim_end_matches(':'), Some(format!("/{path}"))),
        None => (address, None),
    };
    let (host, port) = if let Some((h, p)) = authority.rsplit_once(':')
        && !p.contains(']')
    {
        (h, Some(p.parse::<u16>().context("Invalid SSH port")?))
    } else {
        (authority, None)
    };
    anyhow::ensure!(
        !host.is_empty()
            && !host.starts_with('-')
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"@._-[]:".contains(&b))
            && port != Some(0),
        "Enter an SSH host or ssh://user@host:port/path"
    );
    Ok((host.into(), port, path))
}

pub(super) async fn connect_remote(
    target: &str,
    backend: &str,
) -> Result<(RemoteAppClient, Endpoint, String, Option<String>)> {
    let (host, port, path) = parse_destination(target)?;
    let mut arguments = [
        "-T",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "ConnectTimeout=10",
        "-o",
        "ServerAliveInterval=15",
        "-o",
        "ServerAliveCountMax=2",
    ]
    .map(str::to_owned)
    .to_vec();
    if let Some(port) = port {
        arguments.extend(["-p".into(), port.to_string()]);
    }
    anyhow::ensure!(
        backend
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "Invalid backend"
    );
    arguments.extend(["--".into(), host]);
    let client = RemoteAppClient::connect_ssh(SshCommand {
        arguments,
        workspace: path,
        attach: format!("app-server --ssh-attach --backend {backend}"),
    })
    .await?;
    let response = client
        .request(JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(1.into()),
            method: "desktop/sshInfo".into(),
            params: None,
        })
        .await;
    let data = response
        .result
        .context("The SSH host did not return workspace information")?;
    let cwd = data["cwd"]
        .as_str()
        .context("Missing remote workspace path")?
        .to_owned();
    Ok((
        client,
        serde_json::from_value(data["endpoint"].clone())?,
        cwd,
        data["branch"].as_str().map(str::to_owned),
    ))
}

pub(super) async fn current_branch(project: &Path) -> Option<String> {
    let output = tokio::process::Command::new("git")
        .current_dir(project)
        .args(["symbolic-ref", "--quiet", "--short", "HEAD"])
        .output()
        .await
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

pub(crate) async fn serve(args: &[String]) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let (_, _, dir) = config(args, &cwd)?;
    let (client, info) = ensure_server(args, &dir, &cwd).await?;
    remote_client_stdio::serve(
        client,
        serde_json::json!({"endpoint":info,"cwd":cwd, "branch":current_branch(&cwd).await}),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ssh_destination_preserves_host_port_and_workspace() {
        assert_eq!(
            parse_destination("studio").unwrap(),
            ("studio".into(), None, None)
        );
        assert_eq!(
            parse_destination("studio:/work/my project").unwrap(),
            ("studio".into(), None, Some("/work/my project".into()))
        );
        assert_eq!(
            parse_destination("ssh://me@[::1]:2222/work").unwrap(),
            ("me@[::1]".into(), Some(2222), Some("/work".into()))
        );
        for invalid in ["", "-X", "host;cmd", "host:65536", "host:0"] {
            assert!(parse_destination(invalid).is_err());
        }
    }
}
