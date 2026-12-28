//! `roder mcp`: set up the MCP servers Roder runs. A Roder that is already
//! open applies every change by itself.

use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Context;
use roder_api::mcp_servers::{McpServerInfo, McpServerLogin, McpServerSource, McpServerStatus};
use roder_ext_mcp::{McpManager, McpManagerConfig, McpServerConfig};
use serde_json::{Map, Value, json};

const USAGE: &str = "usage: roder mcp <command>

  list [--json]                         Show servers, their state and tools
  add <name> <url> [options]            Add a remote server (streamable HTTP)
  add <name> [options] -- <command...>  Add a local server
  remove <name>                         Remove a server and its sign-in
  enable <name>                         Turn a server on, or approve a project's server
  disable <name>                        Turn a server off
  login <name> | logout <name>          Sign in or out in the browser

options for add:
  --project                Write to .mcp.json in this folder, not to your own mcp.json
  --header 'Name: value'   Send a header, for example 'Authorization: Bearer ${API_TOKEN}'
  --env NAME=value         Set an environment variable for a local server

Write secrets as ${NAME}: Roder reads them from its environment when it connects.
Changes apply to a running Roder right away.";

/// Longest wait for servers to answer before showing them as connecting.
const LIST_WAIT: Duration = Duration::from_secs(30);

/// The manager for this process: the user's servers and those of `workspace`.
pub(crate) fn manager(workspace: Option<PathBuf>, built_in: Vec<McpServerConfig>) -> McpManager {
    let config_dir = roder_config::config_dir();
    let data_dir = std::env::var_os(roder_config::RODER_DATA_DIR_ENV)
        .map_or_else(|| config_dir.clone(), PathBuf::from);
    McpManager::new(McpManagerConfig {
        auth_dir: roder_api::cli_identity::auth_dir_or(data_dir.join("auth")),
        config_dir,
        workspace,
        built_in,
    })
}

pub(crate) async fn run_mcp_cli(args: &[String]) -> anyhow::Result<()> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let manager = manager(std::env::current_dir().ok(), Vec::new());
    match args.as_slice() {
        ["list"] | ["list", "--json"] => {
            manager.reload();
            manager.wait_until_settled(LIST_WAIT).await;
            let (servers, problems) = (manager.servers(), manager.problems());
            let text = if args.len() == 2 {
                let mut text = serde_json::to_string_pretty(
                    &json!({"servers": servers, "problems": problems}),
                )?;
                text.push('\n');
                text
            } else {
                render_list(&servers, &problems)
            };
            std::io::stdout().write_all(text.as_bytes())?;
        }
        ["add", rest @ ..] => {
            let new = parse_add(rest)?;
            manager.add(&new.name, new.entry, new.project)?;
            println!("Added {}.", new.name);
            return report(&manager, &new.name).await;
        }
        ["remove", name] => {
            manager.remove(name)?;
            println!("Removed {name}.");
        }
        ["enable", name] => {
            manager.set_enabled(name, true)?;
            println!("Enabled {name}.");
            return report(&manager, name).await;
        }
        ["disable", name] => {
            manager.set_enabled(name, false)?;
            println!("Disabled {name}.");
        }
        ["login", name] => {
            manager.reload();
            manager.wait_until_settled(LIST_WAIT).await;
            let url = manager.login(name).await?;
            println!("Sign in to {name} in your browser. If it did not open, go to:\n{url}");
            open_browser(&url);
            manager.wait_for_login(name).await?;
            println!("Signed in to {name}.");
            return report(&manager, name).await;
        }
        ["logout", name] => {
            manager.reload();
            manager.logout(name)?;
            println!("Signed out of {name}.");
        }
        [] | ["help" | "--help" | "-h", ..] => println!("{USAGE}"),
        _ => anyhow::bail!("{USAGE}"),
    }
    Ok(())
}

/// Says whether a server works now that it was changed.
async fn report(manager: &McpManager, name: &str) -> anyhow::Result<()> {
    manager.wait_until_settled(LIST_WAIT).await;
    let servers = manager.servers();
    let server = servers
        .iter()
        .find(|server| server.name == name)
        .with_context(|| format!("{name} is missing"))?;
    println!("{}", state_line(server));
    Ok(())
}

struct NewServer {
    name: String,
    entry: Value,
    project: bool,
}

fn parse_add(args: &[&str]) -> anyhow::Result<NewServer> {
    let split = args.iter().position(|arg| *arg == "--");
    let (args, command) = match split {
        Some(at) => (&args[..at], &args[at + 1..]),
        None => (args, &[][..]),
    };
    let mut project = false;
    let mut headers = Map::new();
    let mut env = Map::new();
    let mut names = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match *arg {
            "--project" => project = true,
            "--header" => {
                let header = args.next().context("--header needs 'Name: value'")?;
                let (name, value) = header
                    .split_once(':')
                    .context("--header needs 'Name: value'")?;
                headers.insert(name.trim().into(), value.trim().into());
            }
            "--env" => {
                let variable = args.next().context("--env needs NAME=value")?;
                let (name, value) = variable.split_once('=').context("--env needs NAME=value")?;
                env.insert(name.into(), value.into());
            }
            flag if flag.starts_with('-') => anyhow::bail!("unknown option {flag}\n\n{USAGE}"),
            name => names.push(name),
        }
    }
    let (name, mut entry) = match (names.as_slice(), command) {
        ([name, url], []) => (*name, json!({ "type": "http", "url": url })),
        ([name], [command, args @ ..]) => (*name, json!({ "command": command, "args": args })),
        _ => anyhow::bail!("give a URL, or a command after --\n\n{USAGE}"),
    };
    let remote = command.is_empty();
    anyhow::ensure!(
        remote || headers.is_empty(),
        "--header is for remote servers"
    );
    anyhow::ensure!(!remote || env.is_empty(), "--env is for local servers");
    if !headers.is_empty() {
        entry["headers"] = Value::Object(headers);
    }
    if !env.is_empty() {
        entry["env"] = Value::Object(env);
    }
    Ok(NewServer {
        name: name.to_string(),
        entry,
        project,
    })
}

fn render_list(servers: &[McpServerInfo], problems: &[String]) -> String {
    let mut out = String::new();
    for problem in problems {
        out.push_str(&format!("Cannot read {problem}\n"));
    }
    if servers.is_empty() && problems.is_empty() {
        return "No MCP servers yet. Add one with `roder mcp add`.\n".to_string();
    }
    for server in servers {
        let source = match server.source {
            McpServerSource::User => "yours",
            McpServerSource::Project => "this project",
            McpServerSource::BuiltIn => "built in",
        };
        out.push_str(&format!(
            "{} ({source})\n  {}\n  {}\n",
            server.name,
            server.target,
            state_line(server)
        ));
        if !server.variables.is_empty() {
            let variables = server.variables.join(", ");
            out.push_str(&format!("  environment variables: {variables}\n"));
        }
        if !server.tools.is_empty() {
            out.push_str(&format!("  tools: {}\n", server.tools.join(", ")));
        }
    }
    out
}

fn state_line(server: &McpServerInfo) -> String {
    let name = &server.name;
    let state = match server.status {
        McpServerStatus::Disabled => "off".to_string(),
        McpServerStatus::NeedsApproval => format!(
            "off: this project's file added it. Check what it runs, then `roder mcp enable {name}`"
        ),
        McpServerStatus::Connecting => "still connecting".to_string(),
        McpServerStatus::NeedsLogin => format!("needs a sign-in: `roder mcp login {name}`"),
        McpServerStatus::SigningIn => "signing in".to_string(),
        McpServerStatus::Connected => {
            let signed_in = match server.login {
                McpServerLogin::SignedIn => ", signed in",
                _ => "",
            };
            let count = server.tools.len();
            let tools = if count == 1 { "tool" } else { "tools" };
            format!("connected, {count} {tools}{signed_in}")
        }
        McpServerStatus::Failed => "failed".to_string(),
    };
    match &server.error {
        Some(error) => format!("{state}: {error}"),
        None => state,
    }
}

fn open_browser(url: &str) {
    let (program, args): (&str, &[&str]) = if cfg!(target_os = "macos") {
        ("open", &[])
    } else if cfg!(windows) {
        ("rundll32", &["url.dll,FileProtocolHandler"])
    } else {
        ("xdg-open", &[])
    };
    let quiet = std::process::Stdio::null;
    // The address is printed too, so a machine without a browser still works.
    let _ = std::process::Command::new(program)
        .args(args)
        .arg(url)
        .stdin(quiet())
        .stdout(quiet())
        .stderr(quiet())
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_builds_the_entry_from_its_arguments() {
        let new = parse_add(&["docs", "https://a.example/mcp", "--header", "X-Key: ${KEY}"]);
        let new = new.unwrap();
        assert_eq!((new.name.as_str(), new.project), ("docs", false));
        let expected = json!({
            "type": "http", "url": "https://a.example/mcp", "headers": { "X-Key": "${KEY}" }
        });
        assert_eq!(new.entry, expected);

        let new = parse_add(&[
            "fs",
            "--project",
            "--env",
            "A=b=c",
            "--",
            "npx",
            "-y",
            "srv",
        ]);
        let new = new.unwrap();
        assert!(new.project);
        let expected = json!({ "command": "npx", "args": ["-y", "srv"], "env": { "A": "b=c" } });
        assert_eq!(new.entry, expected);
    }

    #[test]
    fn add_rejects_mixed_or_missing_targets() {
        for args in [
            &["docs"][..],
            &["docs", "https://a", "--", "npx"],
            &["docs", "--header", "A: b", "--", "npx"],
            &["docs", "https://a", "--env", "A=b"],
            &["docs", "https://a", "--nope"],
        ] {
            assert!(parse_add(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn commands_that_run_turns_wait_for_the_servers() {
        let options = crate::args::parse_cli_options(&[]).unwrap();
        assert_eq!(options.mcp_start, crate::McpStart::Wait);
    }
}
