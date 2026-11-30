mod helpers;
mod scanner;
#[cfg(test)]
mod tests;

use roder_api::workflow::{
    WorkflowImportItem, WorkflowImportScan, WorkflowImportState, WorkflowSourceType,
};
use std::path::{Path, PathBuf};
use time::OffsetDateTime;

use scanner::Scanner;

#[derive(Debug, Clone)]
pub struct WorkflowScanOptions {
    pub workspace: PathBuf,
    pub include_user: bool,
    pub user_roots: Vec<PathBuf>,
}

impl WorkflowScanOptions {
    pub fn new(workspace: impl Into<PathBuf>) -> Self {
        Self {
            workspace: workspace.into(),
            include_user: false,
            user_roots: Vec::new(),
        }
    }
}

pub fn scan_workflow_imports(options: WorkflowScanOptions) -> WorkflowImportScan {
    let workspace = options.workspace;
    let detected_at = OffsetDateTime::now_utc();
    let mut scanner = Scanner {
        workspace: workspace.clone(),
        detected_at,
        items: Vec::new(),
        errors: Vec::new(),
    };

    scanner.scan_repo_root();
    scanner.scan_skills(&workspace.join(".agents").join("skills"));
    scanner.scan_slash_commands(&workspace.join(".agents").join("commands"));
    scanner.scan_slash_commands(&workspace.join(".claude").join("commands"));
    scanner.scan_slash_commands(&workspace.join(".roder").join("commands"));
    scanner.scan_mcp_config(&workspace.join(".mcp.json"));
    scanner.scan_mcp_config(&workspace.join(".cursor").join("mcp.json"));
    scanner.scan_mcp_config(&workspace.join("mcp.toml"));
    scanner.scan_mcp_config(&workspace.join("mcp.yaml"));
    scanner.scan_hook_config(&workspace.join(".codex").join("hooks.json"));
    scanner.scan_hook_config(&workspace.join(".cursor").join("hooks.json"));
    scanner.scan_plugins(&workspace.join(".agents").join("plugins"));
    scanner.scan_plugin_manifest(&workspace.join(".codex-plugin").join("plugin.json"));

    if options.include_user {
        for root in options.user_roots {
            scanner.scan_skills(&root.join("skills"));
            scanner.scan_slash_commands(&root.join("commands"));
            scanner.scan_mcp_config(&root.join("mcp.json"));
        }
        scanner.scan_installed_marketplace_plugins();
    }

    scanner.items.sort_by(|left, right| left.id.cmp(&right.id));
    WorkflowImportScan {
        workspace: workspace.display().to_string(),
        items: scanner.items,
        errors: scanner.errors,
    }
}

pub fn enabled_workflow_skill_import_paths(
    workspace: &Path,
    scan: &WorkflowImportScan,
) -> Vec<PathBuf> {
    scan.items
        .iter()
        .filter_map(|item| workflow_skill_import_path(workspace, item))
        .collect()
}

pub fn workflow_skill_import_path(workspace: &Path, item: &WorkflowImportItem) -> Option<PathBuf> {
    if item.state != WorkflowImportState::Enabled
        || item.source.source_type != WorkflowSourceType::Skill
    {
        return None;
    }
    let path = PathBuf::from(&item.source.path);
    Some(if path.is_absolute() {
        path
    } else {
        workspace.join(path)
    })
}
