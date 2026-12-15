use super::*;
use roder_app_server::remote_client_stdio::{self, RemoteShell, SshCommand};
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

pub fn remote_shell(target: &str) -> Result<(RemoteShell, Option<String>)> {
    if let Some(destination) = target.strip_prefix("computesdk://") {
        let (id, path) = destination
            .split_once('/')
            .map_or((destination, None), |(id, path)| {
                (id, Some(format!("/{path}")))
            });
        anyhow::ensure!(
            !destination.chars().any(char::is_control),
            "Invalid ComputeSDK path"
        );
        let sandbox = remote_client_stdio::Compute::new(id, || {
            crate::compute::config()?.resolve_auth_token()
        })?;
        return Ok((RemoteShell::Compute(sandbox), path));
    }
    if let Some(destination) = target.strip_prefix("boat://") {
        let (id, path) = destination
            .split_once('/')
            .map_or((destination, None), |(id, path)| {
                (id, Some(format!("/{path}")))
            });
        anyhow::ensure!(
            id.strip_prefix("bx_")
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()))
                && !destination.chars().any(char::is_control),
            "Invalid Boat destination"
        );
        return Ok((RemoteShell::Boat(id.into()), path));
    }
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
    arguments.extend(["--".into(), host]);
    Ok((RemoteShell::OpenSsh(arguments), path))
}

pub(super) async fn connect_remote(
    target: &str,
    backend: &str,
) -> Result<(RemoteAppClient, Endpoint, String, Option<String>)> {
    let (transport, path) = remote_shell(target)?;
    anyhow::ensure!(
        backend
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "Invalid backend"
    );
    let client = RemoteAppClient::connect_ssh(SshCommand {
        transport,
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
    let (client, info) = ensure_server(args, &dir, &cwd, None, Frontend::Flash).await?;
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

#[cfg(test)]
mod boat_tests {
    use super::*;

    #[test]
    fn boat_transport_is_explicit_and_preserves_paths() {
        let (shell, dir) = remote_shell("boat://bx_a123/home/user/my project").unwrap();
        assert!(matches!(shell,RemoteShell::Boat(id) if id=="bx_a123"));
        assert_eq!(dir.as_deref(), Some("/home/user/my project"));
        assert!(matches!(
            remote_shell("bx_a123").unwrap().0,
            RemoteShell::OpenSsh(_)
        ));
        for invalid in [
            "boat://--help",
            "boat://bx_",
            "boat://bx_foo;cmd",
            "boat://bx_foo/dir\ncmd",
        ] {
            assert!(remote_shell(invalid).is_err());
        }
    }

    #[tokio::test]
    #[ignore = "requires RODER_LIVE_BOAT_TARGET and a bundled Flash server"]
    async fn boat_attach_live() {
        let target = std::env::var("RODER_LIVE_BOAT_TARGET").unwrap();
        assert!(target.starts_with("boat://"));
        let (client, _, cwd, _) = connect_remote(&target, "roder").await.unwrap();
        assert_eq!(Some(cwd), remote_shell(&target).unwrap().1);
        drop(client);
    }
}

#[cfg(test)]
mod compute_tests {
    use super::*;
    #[test]
    fn compute_destination_is_a_sandbox_and_an_optional_workspace() {
        let target = "computesdk://12345678-0000-0000-0000-123456789abc/home/user/project one";
        let (shell, dir) = remote_shell(target).unwrap();
        assert!(matches!(shell, RemoteShell::Compute(_)));
        assert_eq!(dir.as_deref(), Some("/home/user/project one"));
        for invalid in [
            "computesdk://",
            "computesdk://--help",
            "computesdk://../other",
        ] {
            assert!(remote_shell(invalid).is_err());
        }
    }

    #[tokio::test]
    #[ignore = "requires RODER_LIVE_COMPUTE_TARGET and a compatible Flash server"]
    async fn compute_attach_live() -> Result<()> {
        let target = std::env::var("RODER_LIVE_COMPUTE_TARGET")?;
        assert!(target.starts_with("computesdk://"));
        let (client, endpoint, cwd, _) = connect_remote(&target, "roder").await?;
        assert!(cwd.starts_with('/'));
        assert!(endpoint.pid > 0);
        for (method, params) in [
            ("thread/list", serde_json::json!({"limit":5})),
            ("fs/readDirectory", serde_json::json!({"path":cwd})),
        ] {
            let response = client
                .request(JsonRpcRequest {
                    jsonrpc: "2.0".into(),
                    id: Some(2.into()),
                    method: method.into(),
                    params: Some(params),
                })
                .await;
            anyhow::ensure!(
                response.result.is_some(),
                "{method} failed: {:?}",
                response.error
            );
        }
        drop(client);
        let (_, again, path, _) = connect_remote(&target, "roder").await?;
        assert_eq!(again.pid, endpoint.pid);
        assert_eq!(path, cwd);
        Ok(())
    }
}
