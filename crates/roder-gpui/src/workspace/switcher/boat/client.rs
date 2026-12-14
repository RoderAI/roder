use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::{process::Stdio, time::Duration};
use tokio::time::timeout;

#[derive(Clone, Deserialize)]
pub(in crate::workspace::switcher) struct Machine {
    pub id: String,
    pub name: Option<String>,
    pub state: String,
    pub visibility: Option<String>,
}

impl Machine {
    pub fn label(&self) -> &str {
        self.name
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.id)
    }
    pub fn destination(&self) -> String {
        format!("boat://{}", self.id)
    }
}

#[derive(Debug)]
pub(super) struct SignedOut;
impl std::fmt::Display for SignedOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sign in to Boat")
    }
}
impl std::error::Error for SignedOut {}

async fn run(args: &[&str]) -> Result<Value> {
    let out = timeout(
        Duration::from_secs(300),
        roder::boat_cli()
            .arg("--json")
            .args(args)
            .stdin(Stdio::null())
            .output(),
    )
    .await
    .context("Boat timed out. Refresh machines before retrying.")?
    .context("Install the Boat CLI to continue")?;
    if !out.status.success()
        && [&out.stdout, &out.stderr].iter().any(|stream| {
            stream.split(|b| *b == b'\n').any(|line| {
                serde_json::from_slice::<Value>(line)
                    .is_ok_and(|v| v["code"] == "unauthorized" || v["status"] == 401)
            })
        })
    {
        return Err(SignedOut.into());
    }
    // Never display raw CLI output. It may contain sign-in or desktop tokens.
    ensure!(
        out.status.success(),
        "Boat {} failed. Check sign-in and machine status.",
        args[0]
    );
    Ok(out
        .stdout
        .split(|b| *b == b'\n')
        .rev()
        .find_map(|l| serde_json::from_slice(l).ok())
        .unwrap_or(Value::Null))
}

pub(super) async fn list() -> Result<Vec<Machine>> {
    let result = run(&["list", "--all"]).await?;
    let machines: Vec<Machine> = serde_json::from_value(result["sandboxes"].clone())?;
    for m in &machines {
        roder::remote_shell(&m.destination())?;
    }
    Ok(machines)
}

pub(super) async fn login(google: bool, wait: bool) -> Result<Option<String>> {
    let mut args = vec!["login"];
    if google {
        args.push("--google");
    }
    if wait {
        args.push("--wait");
    }
    let result = run(&args).await?;
    if wait {
        return Ok(None);
    }
    Ok(Some(web_url(&result, "url")?))
}

fn web_url(result: &Value, key: &str) -> Result<String> {
    result[key]
        .as_str()
        .filter(|url| url.starts_with("https://boat.dev/"))
        .map(str::to_owned)
        .context("Boat did not return a valid browser link")
}

pub(super) async fn desktop(id: &str) -> Result<String> {
    web_url(&run(&["desktop", id]).await?, "viewerUrl")
}

pub(super) async fn create() -> Result<String> {
    let result = run(&[
        "new",
        "--visibility",
        "private",
        "--no-env",
        "--name",
        "roder-flash",
        "--ttl",
        "3600",
    ])
    .await?;
    let id = result["sandbox"]["id"]
        .as_str()
        .or_else(|| result["id"].as_str())
        .context("Refresh Boat to find the new machine")?;
    let target = format!("boat://{id}");
    roder::remote_shell(&target)?;
    Ok(target)
}

pub(super) async fn change(action: &str, id: &str) -> Result<()> {
    run(&[action, id]).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_links_require_boat_origin() {
        for url in [
            "https://boat.dev.example.org/",
            "http://boat.dev/",
            "file:///tmp/example",
        ] {
            assert!(web_url(&serde_json::json!({"url":url}), "url").is_err());
        }
    }

    #[tokio::test]
    #[ignore = "Requires an authenticated Boat CLI and RODER_LIVE_BOAT_ID"]
    async fn boat_workspace_live() {
        let id = std::env::var("RODER_LIVE_BOAT_ID").unwrap();
        let machine = list()
            .await
            .unwrap()
            .into_iter()
            .find(|m| m.id == id)
            .unwrap();
        let dest =
            crate::workspace::switcher::checkout::setup(&machine.destination(), "roderai/roder")
                .await
                .unwrap();
        assert_eq!(dest, format!("boat://{id}/home/user/roder"));
        assert!(desktop(&id).await.is_ok());
    }
}
