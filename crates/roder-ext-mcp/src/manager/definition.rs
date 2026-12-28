//! Server entries as written in an MCP config file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Context;
use roder_api::mcp_servers::McpServerSource;
use serde_json::{Map, Value};

use crate::config::{McpServerConfig, parse_mcp_servers_json};
use crate::oauth::{OauthClientConfig, sha256_hex};

/// One server entry, unexpanded: `${NAME}` references are only read when the
/// server is about to connect.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Definition {
    pub name: String,
    pub source: McpServerSource,
    pub path: Option<PathBuf>,
    pub entry: Value,
    /// Set instead of `entry` for servers Roder adds itself.
    pub built_in: Option<McpServerConfig>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Transport {
    Http {
        config: McpServerConfig,
        oauth: OauthClientConfig,
    },
    Local {
        command: String,
        args: Vec<String>,
        env: BTreeMap<String, String>,
        cwd: Option<String>,
    },
}

/// The servers in a config file, in file order.
pub(super) fn parse(
    raw: &str,
    source: McpServerSource,
    path: &Path,
) -> anyhow::Result<Vec<Definition>> {
    let value: Value = serde_json::from_str(raw)?;
    anyhow::ensure!(value.is_object(), "expected a JSON object");
    let Some(servers) = value.get("mcpServers").or_else(|| value.get("servers")) else {
        return Ok(Vec::new());
    };
    let servers = servers
        .as_object()
        .context("\"mcpServers\" must be an object")?;
    Ok(servers
        .iter()
        .map(|(name, entry)| Definition {
            name: name.clone(),
            source,
            path: Some(path.to_path_buf()),
            entry: entry.clone(),
            built_in: None,
        })
        .collect())
}

pub(super) fn check_name(name: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        !name.is_empty()
            && name != "roder"
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
        "a server name can only use letters, digits, '-' and '_', and cannot be \"roder\""
    );
    Ok(())
}

impl Definition {
    pub fn built_in(config: McpServerConfig) -> Self {
        Self {
            name: config.name.clone(),
            source: McpServerSource::BuiltIn,
            path: None,
            entry: Value::Null,
            built_in: Some(config),
        }
    }

    pub fn disabled_in_file(&self) -> bool {
        self.entry["disabled"] == true || self.entry["enabled"] == false
    }

    pub fn is_local(&self) -> bool {
        self.entry["command"].is_string()
    }

    /// Only Claude Code speaks the retired SSE transport.
    pub fn is_sse(&self) -> bool {
        let kind = self
            .entry
            .get("type")
            .or_else(|| self.entry.get("transport"));
        !self.is_local()
            && kind
                .and_then(Value::as_str)
                .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("sse"))
    }

    pub fn reads_environment(&self) -> bool {
        self.entry.to_string().contains("${")
    }

    /// Identifies what this entry would do. An approval covers one digest, so
    /// changing the command later needs a new one.
    pub fn digest(&self) -> String {
        let mut entry = self.entry.clone();
        if let Some(entry) = entry.as_object_mut() {
            entry.shift_remove("disabled");
            entry.shift_remove("enabled");
        }
        sha256_hex(entry.to_string().as_bytes())
    }

    /// The URL without its query, or the command line, as written.
    pub fn target(&self) -> String {
        if let Some(config) = &self.built_in {
            return config.url.clone();
        }
        let Some(command) = self.entry["command"].as_str() else {
            // A query string can hold an API key.
            let url = self.entry["url"].as_str().unwrap_or_default();
            return url.split('?').next().unwrap_or_default().to_string();
        };
        let args = self.entry["args"].as_array().into_iter().flatten();
        std::iter::once(command)
            .chain(args.filter_map(Value::as_str))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Names of the variables the entry sets or reads. They can change what a
    /// program does, so they belong in front of whoever approves it.
    pub fn variables(&self) -> Vec<String> {
        let mut names: Vec<String> = self.entry["env"]
            .as_object()
            .into_iter()
            .flat_map(|env| env.keys().cloned())
            .collect();
        let text = self.entry.to_string();
        names.extend(text.split("${").skip(1).filter_map(|rest| {
            let (reference, _) = rest.split_once('}')?;
            reference.split(":-").next().map(str::to_string)
        }));
        names.sort();
        names.dedup();
        names
    }

    /// The address a login is stored under, when signing in can apply.
    pub fn login_url(&self) -> Option<String> {
        match self.transport() {
            Ok(Transport::Http { config, .. })
                if self.built_in.is_none() && !has_credential(&config) =>
            {
                Some(config.url)
            }
            _ => None,
        }
    }

    pub fn transport(&self) -> anyhow::Result<Transport> {
        if let Some(config) = &self.built_in {
            return Ok(Transport::Http {
                config: config.clone(),
                oauth: OauthClientConfig::default(),
            });
        }
        check_name(&self.name)?;
        anyhow::ensure!(
            !self.is_sse(),
            "the SSE transport is not supported; use the server's streamable HTTP address"
        );
        let entry = expand(&self.entry)?;
        if let Some(command) = entry["command"].as_str().map(str::trim) {
            anyhow::ensure!(!command.is_empty(), "\"command\" is empty");
            let strings = |value: &Value| -> anyhow::Result<Vec<String>> {
                value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|item| item.as_str().map(str::to_string))
                    .collect::<Option<_>>()
                    .context("\"args\" must be a list of strings")
            };
            let env = entry["env"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(name, value)| Some((name.clone(), value.as_str()?.to_string())))
                .collect::<Option<_>>()
                .context("\"env\" values must be strings")?;
            return Ok(Transport::Local {
                command: command.to_string(),
                args: strings(&entry["args"])?,
                env,
                cwd: entry["cwd"].as_str().map(str::to_string),
            });
        }
        let url = entry["url"]
            .as_str()
            .context("the entry needs a \"url\" or a \"command\"")?;
        let url = reqwest::Url::parse(url.trim()).context("invalid \"url\"")?;
        anyhow::ensure!(
            matches!(url.scheme(), "http" | "https"),
            "\"url\" must start with http:// or https://"
        );
        let oauth = match entry.get("oauth") {
            Some(oauth) => serde_json::from_value(oauth.clone()).context("invalid \"oauth\"")?,
            None => OauthClientConfig::default(),
        };
        let single = serde_json::json!({ "mcpServers": { self.name.as_str(): entry } });
        let config = parse_mcp_servers_json(&single.to_string())?
            .pop()
            .context("invalid server entry")?;
        Ok(Transport::Http { config, oauth })
    }
}

/// Whether the config itself says how to authenticate.
pub(super) fn has_credential(config: &McpServerConfig) -> bool {
    config.auth_token.is_some()
        || config.auth_token_env.is_some()
        || config.auth_token_file.is_some()
        || config
            .headers
            .keys()
            .any(|name| name.eq_ignore_ascii_case("authorization"))
}

/// Replaces `${NAME}` and `${NAME:-default}` in every string.
fn expand(value: &Value) -> anyhow::Result<Value> {
    Ok(match value {
        Value::String(text) => Value::String(expand_text(text, |name| std::env::var(name).ok())?),
        Value::Array(items) => Value::Array(items.iter().map(expand).collect::<Result<_, _>>()?),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| Ok((key.clone(), expand(value)?)))
                .collect::<anyhow::Result<Map<_, _>>>()?,
        ),
        other => other.clone(),
    })
}

fn expand_text(text: &str, read: impl Fn(&str) -> Option<String>) -> anyhow::Result<String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("${") {
        let Some((reference, tail)) = after.split_once('}') else {
            break;
        };
        out.push_str(before);
        let (name, default) = match reference.split_once(":-") {
            Some((name, default)) => (name, Some(default)),
            None => (reference, None),
        };
        let value = read(name)
            .filter(|value| !value.is_empty())
            .or_else(|| default.map(str::to_string))
            .with_context(|| format!("{name} is not set in the environment Roder started with"))?;
        out.push_str(&value);
        rest = tail;
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn definition(entry: Value) -> Definition {
        Definition {
            name: "demo".into(),
            source: McpServerSource::User,
            path: None,
            entry,
            built_in: None,
        }
    }

    #[test]
    fn references_expand_and_missing_ones_are_named() {
        let read = |name: &str| (name == "TOKEN").then(|| "secret".to_string());
        assert_eq!(
            expand_text("Bearer ${TOKEN}", read).unwrap(),
            "Bearer secret"
        );
        assert_eq!(
            expand_text("${NOPE:-x}/${TOKEN}", read).unwrap(),
            "x/secret"
        );
        assert_eq!(expand_text("$TOKEN ${open", read).unwrap(), "$TOKEN ${open");
        let error = expand_text("${NOPE}", read).unwrap_err().to_string();
        assert!(error.contains("NOPE is not set"), "{error}");
    }

    #[test]
    fn an_approval_covers_the_command_but_not_the_on_off_switch() {
        let one = definition(serde_json::json!({"command": "a", "disabled": true}));
        let two = definition(serde_json::json!({"command": "a"}));
        let three = definition(serde_json::json!({"command": "a", "args": ["--more"]}));
        assert_eq!(one.digest(), two.digest());
        assert_ne!(two.digest(), three.digest());
    }

    #[test]
    fn an_entry_lists_the_variables_it_sets_and_reads() {
        let entry = definition(serde_json::json!({
            "command": "a", "args": ["${TOKEN:-x}"], "env": {"PATH": "/tmp", "KEY": "${TOKEN}"}
        }));
        assert_eq!(entry.variables(), ["KEY", "PATH", "TOKEN"]);
    }

    #[test]
    fn a_configured_credential_rules_out_signing_in() {
        let entry = |headers| {
            definition(serde_json::json!({"url": "https://a.example/mcp", "headers": headers}))
        };
        assert_eq!(
            entry(serde_json::json!({"X-Team": "1"}))
                .login_url()
                .as_deref(),
            Some("https://a.example/mcp")
        );
        for auth in ["Bearer abc", "Basic abc"] {
            let headers = serde_json::json!({"authorization": auth});
            assert_eq!(entry(headers).login_url(), None);
        }
    }

    #[test]
    fn bad_entries_say_what_is_wrong() {
        for (entry, reason) in [
            (serde_json::json!({}), "needs a \"url\" or a \"command\""),
            (serde_json::json!({"url": "ftp://a"}), "http"),
            (
                serde_json::json!({"type": "sse", "url": "https://a"}),
                "SSE",
            ),
            (
                serde_json::json!({"command": "a", "args": [1]}),
                "list of strings",
            ),
        ] {
            let error = definition(entry).transport().unwrap_err().to_string();
            assert!(error.contains(reason), "{error}");
        }
    }
}
