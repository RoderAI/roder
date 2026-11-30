use roder_api::workflow::{
    WorkflowImportError, WorkflowImportItem, WorkflowImportRisk, WorkflowImportState,
    WorkflowSource, WorkflowSourceType,
};
use std::fs;
use std::path::{Path, PathBuf};
use time::OffsetDateTime;

use super::helpers::{
    file_hash, front_matter_value, import_id, manifest_has_command_capable_components,
    marketplace_manifest_risk, parse_structured, redact_json, truncate,
};

struct ItemDraft<'a> {
    path: &'a Path,
    source_type: WorkflowSourceType,
    source_name: Option<&'a str>,
    title: &'a str,
    summary: &'a str,
    risk: WorkflowImportRisk,
    command_capable: bool,
    preview: serde_json::Value,
}

pub(super) struct Scanner {
    pub(super) workspace: PathBuf,
    pub(super) detected_at: OffsetDateTime,
    pub(super) items: Vec<WorkflowImportItem>,
    pub(super) errors: Vec<WorkflowImportError>,
}

impl Scanner {
    pub(super) fn scan_repo_root(&mut self) {
        for name in ["AGENTS.md", "CLAUDE.md"] {
            let path = self.workspace.join(name);
            if path.exists() {
                self.push_markdown_guidance(&path, name);
            }
        }
        let readme = self.workspace.join("README.md");
        if let Ok(text) = fs::read_to_string(&readme)
            && text.to_ascii_lowercase().contains("agent")
        {
            self.push(ItemDraft {
                path: &readme,
                source_type: WorkflowSourceType::Guidance,
                source_name: None,
                title: "README agent guidance",
                summary: "Repository README contains agent-facing workflow guidance.",
                risk: WorkflowImportRisk::Passive,
                command_capable: false,
                preview: serde_json::json!({ "excerpt": truncate(&text, 500) }),
            });
        }
    }

    fn push_markdown_guidance(&mut self, path: &Path, title: &str) {
        match fs::read_to_string(path) {
            Ok(text) => self.push(ItemDraft {
                path,
                source_type: WorkflowSourceType::Guidance,
                source_name: None,
                title,
                summary: "Repository guidance imported as passive context.",
                risk: WorkflowImportRisk::Passive,
                command_capable: false,
                preview: serde_json::json!({ "markdown": truncate(&text, 1_200) }),
            }),
            Err(err) => self.push_error(path, err),
        }
    }

    pub(super) fn scan_skills(&mut self, root: &Path) {
        let Ok(entries) = fs::read_dir(root) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path().join("SKILL.md");
            if !path.exists() {
                continue;
            }
            match fs::read_to_string(&path) {
                Ok(text) => {
                    let title = front_matter_value(&text, "name")
                        .or_else(|| entry.file_name().to_str().map(ToOwned::to_owned))
                        .unwrap_or_else(|| "skill".to_string());
                    let description =
                        front_matter_value(&text, "description").unwrap_or_else(|| {
                            "Skill instructions imported as passive context.".to_string()
                        });
                    self.push(ItemDraft {
                        path: &path,
                        source_type: WorkflowSourceType::Skill,
                        source_name: None,
                        title: &title,
                        summary: &description,
                        risk: WorkflowImportRisk::Passive,
                        command_capable: false,
                        preview: serde_json::json!({
                            "name": title,
                            "description": description,
                            "markdown": truncate(&text, 1_200),
                        }),
                    });
                }
                Err(err) => self.push_error(&path, err),
            }
        }
    }

    pub(super) fn scan_slash_commands(&mut self, root: &Path) {
        let Ok(entries) = fs::read_dir(root) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("md") {
                continue;
            }
            match fs::read_to_string(&path) {
                Ok(text) => {
                    let command = path
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .unwrap_or("command")
                        .to_string();
                    self.push(ItemDraft {
                        path: &path,
                        source_type: WorkflowSourceType::SlashCommand,
                        source_name: None,
                        title: &format!("/{command}"),
                        summary: "Slash command imported for preview before use.",
                        risk: WorkflowImportRisk::Passive,
                        command_capable: false,
                        preview: serde_json::json!({
                            "name": command,
                            "markdown": truncate(&text, 1_200),
                        }),
                    });
                }
                Err(err) => self.push_error(&path, err),
            }
        }
    }

    pub(super) fn scan_mcp_config(&mut self, path: &Path) {
        if !path.exists() {
            return;
        }
        match fs::read_to_string(path) {
            Ok(text) => match parse_structured(path, &text) {
                Ok(value) => {
                    let servers = value
                        .get("mcpServers")
                        .or_else(|| value.get("servers"))
                        .and_then(serde_json::Value::as_object);
                    let Some(servers) = servers else {
                        self.push(ItemDraft {
                            path,
                            source_type: WorkflowSourceType::McpServer,
                            source_name: None,
                            title: "MCP config",
                            summary: "MCP config file detected without mcpServers entries.",
                            risk: WorkflowImportRisk::Unknown,
                            command_capable: true,
                            preview: redact_json(value),
                        });
                        return;
                    };
                    for (name, server) in servers {
                        let preview = redact_json(server.clone());
                        let command_capable = server.get("command").is_some()
                            || server.get("args").is_some()
                            || server.get("transport").is_some();
                        self.push(ItemDraft {
                            path,
                            source_type: WorkflowSourceType::McpServer,
                            source_name: Some(name),
                            title: &format!("MCP server {name}"),
                            summary: "MCP server import remains disabled until explicitly enabled.",
                            risk: WorkflowImportRisk::StartsProcess,
                            command_capable,
                            preview,
                        });
                    }
                }
                Err(message) => self.errors.push(WorkflowImportError {
                    path: self.display_path(path),
                    message,
                }),
            },
            Err(err) => self.push_error(path, err),
        }
    }

    pub(super) fn scan_hook_config(&mut self, path: &Path) {
        if !path.exists() {
            return;
        }
        match fs::read_to_string(path) {
            Ok(text) => match parse_structured(path, &text) {
                Ok(value) => self.push(ItemDraft {
                    path,
                    source_type: WorkflowSourceType::Hook,
                    source_name: None,
                    title: "Hook config",
                    summary: "Hook config detected; execution remains policy-controlled.",
                    risk: WorkflowImportRisk::RunsHook,
                    command_capable: true,
                    preview: redact_json(value),
                }),
                Err(message) => self.errors.push(WorkflowImportError {
                    path: self.display_path(path),
                    message,
                }),
            },
            Err(err) => self.push_error(path, err),
        }
    }

    pub(super) fn scan_plugins(&mut self, root: &Path) {
        let Ok(entries) = fs::read_dir(root) else {
            return;
        };
        for entry in entries.flatten() {
            self.scan_plugin_manifest(&entry.path().join("plugin.json"));
        }
    }

    pub(super) fn scan_plugin_manifest(&mut self, path: &Path) {
        if !path.exists() {
            return;
        }
        match fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str::<serde_json::Value>(&text) {
                Ok(value) => {
                    let name = value
                        .get("name")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("plugin")
                        .to_string();
                    self.push(ItemDraft {
                        path,
                        source_type: WorkflowSourceType::Plugin,
                        source_name: Some(&name),
                        title: &format!("Plugin {name}"),
                        summary: "Plugin manifest detected; executable capabilities stay approval-gated.",
                        risk: WorkflowImportRisk::Unknown,
                        command_capable: true,
                        preview: redact_json(value),
                    });
                }
                Err(err) => self.errors.push(WorkflowImportError {
                    path: self.display_path(path),
                    message: err.to_string(),
                }),
            },
            Err(err) => self.push_error(path, err),
        }
    }

    pub(super) fn scan_installed_marketplace_plugins(&mut self) {
        let Ok(store) = crate::marketplaces::load_marketplace_store() else {
            return;
        };
        for plugin in store.installed_plugins.into_iter().filter(|plugin| {
            plugin.state == roder_api::marketplace::MarketplaceInstallState::Installed
        }) {
            let marker_path = PathBuf::from(&plugin.install_path).join("install-preview.json");
            let marker = fs::read_to_string(&marker_path)
                .ok()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                .unwrap_or_else(|| {
                    serde_json::json!({
                        "variantKey": plugin.variant_key,
                        "marketplaceId": plugin.marketplace_id,
                        "pluginId": plugin.plugin_id,
                    })
                });
            let manifest = marker
                .get("manifest")
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            let command_capable = manifest_has_command_capable_components(&manifest);
            let risk = marketplace_manifest_risk(&manifest, command_capable);
            self.push(ItemDraft {
                path: &marker_path,
                source_type: WorkflowSourceType::Plugin,
                source_name: Some(&plugin.variant_key),
                title: &format!("Marketplace plugin {}", plugin.plugin_id),
                summary: "Installed marketplace plugin detected; executable capabilities stay approval-gated.",
                risk,
                command_capable,
                preview: serde_json::json!({
                    "variantKey": plugin.variant_key,
                    "marketplaceId": plugin.marketplace_id,
                    "pluginId": plugin.plugin_id,
                    "identityKey": plugin.identity_key,
                    "installPath": plugin.install_path,
                    "manifest": redact_json(manifest),
                }),
            });
        }
    }

    fn push(&mut self, draft: ItemDraft<'_>) {
        let hash = file_hash(draft.path).unwrap_or_else(|_| "unreadable".to_string());
        let display_path = self.display_path(draft.path);
        let id = import_id(&draft.source_type, &display_path, &hash);
        self.items.push(WorkflowImportItem {
            id,
            title: draft.title.to_string(),
            summary: draft.summary.to_string(),
            source: WorkflowSource {
                source_type: draft.source_type,
                path: display_path,
                name: draft.source_name.map(ToOwned::to_owned),
                hash,
                detected_at: self.detected_at,
            },
            state: WorkflowImportState::Detected,
            risk: draft.risk,
            command_capable: draft.command_capable,
            approval_required: draft.command_capable,
            preview: draft.preview,
            conflicts: Vec::new(),
            enabled_at: None,
        });
    }

    fn push_error(&mut self, path: &Path, err: impl std::fmt::Display) {
        self.errors.push(WorkflowImportError {
            path: self.display_path(path),
            message: err.to_string(),
        });
    }

    fn display_path(&self, path: &Path) -> String {
        path.strip_prefix(&self.workspace)
            .unwrap_or(path)
            .display()
            .to_string()
    }
}
