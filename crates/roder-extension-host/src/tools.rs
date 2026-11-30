use std::path::{Path, PathBuf};
#[cfg(feature = "design")]
use std::sync::Arc;

use roder_api::capabilities::CapabilityRequest;
use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};
use roder_api::tui_status::{PaletteSourceDescriptor, built_in_status_segments};
#[cfg(feature = "browser-use")]
use roder_ext_browser_use::BrowserUseExtension;
#[cfg(feature = "chrome")]
use roder_ext_chrome::ChromeExtension;
#[cfg(feature = "jev")]
use roder_ext_jev::JevExtension;
#[cfg(feature = "webwright")]
use roder_ext_webwright::WebwrightExtension;
#[cfg(feature = "zerolang")]
use roder_ext_zerolang::{ZerolangConfig, ZerolangExtension};
use semver::Version;

use crate::config::DefaultRegistryConfig;
#[cfg(feature = "cua")]
use crate::cua;

#[cfg(feature = "browser-use")]
/// The browser-use provider's settings: `[browser_use]` plus the OpenAI and
/// Anthropic keys Roder already resolved, which only the browser-use server
/// process receives.
pub fn browser_use_config(
    settings: &roder_config::BrowserUseConfig,
    openai_api_key: Option<String>,
    anthropic_api_key: Option<String>,
) -> roder_ext_browser_use::BrowserUseConfig {
    roder_ext_browser_use::BrowserUseConfig {
        headless: settings.headless,
        package: settings
            .package
            .clone()
            .filter(|package| !package.trim().is_empty())
            .unwrap_or_else(|| roder_ext_browser_use::DEFAULT_PACKAGE.to_string()),
        uvx: settings.uvx.clone(),
        openai_api_key,
        anthropic_api_key,
        allowed_domains: roder_ext_browser_use::BrowserUseConfig::from_env().allowed_domains,
    }
}

pub(crate) fn install_platform_extensions(
    builder: &mut ExtensionRegistryBuilder,
    config: &DefaultRegistryConfig,
) -> anyhow::Result<()> {
    builder.install(roder_ext_plan_mode::PlanModeExtension::new(
        config.policy_mode,
    ))?;
    builder.install(roder_ext_task_ledger::TaskLedgerExtension)?;
    builder.install(roder_ext_verification::VerificationExtension)?;
    Ok(())
}

pub(crate) fn install_feature_tools(
    builder: &mut ExtensionRegistryBuilder,
    config: &DefaultRegistryConfig,
) -> anyhow::Result<()> {
    builder.install(roder_ext_task_process::ProcessTaskExtension)?;
    #[cfg(feature = "webwright")]
    builder.install(WebwrightExtension)?;
    #[cfg(feature = "chrome")]
    builder.install(ChromeExtension::new())?;
    #[cfg(feature = "cua")]
    cua::install(builder, config.cua.as_ref())?;
    #[cfg(not(feature = "cua"))]
    if config.cua.as_ref().is_some_and(|cua| cua.enabled) {
        anyhow::bail!("cua desktop tools are not built into this Roder distribution");
    }
    // After every inference engine: Jev's automatic fallback drives the
    // session's model through them.
    #[cfg(feature = "jev")]
    {
        let engines = builder.inference_engines.clone();
        builder.install(JevExtension::new().with_inference_engines(engines))?;
    }
    #[cfg(feature = "browser-use")]
    if let Some(browser_use) = config.browser_use.as_ref().filter(|b| b.enabled) {
        builder.install(BrowserUseExtension::new(browser_use_config(
            browser_use,
            config.openai_api_key.clone(),
            config.anthropic_api_key.clone(),
        )))?;
    }
    #[cfg(feature = "zerolang")]
    builder.install(ZerolangExtension::new(
        config
            .zerolang
            .as_ref()
            .map(zerolang_config)
            .unwrap_or_default(),
    ))?;
    if config.notifications.enabled && config.notifications.terminal {
        builder.install(roder_ext_notify_terminal::TerminalNotifyExtension::new(
            config.notifications.enabled_kinds.clone(),
        ))?;
    }
    if config.notifications.enabled && config.notifications.desktop {
        builder.install(roder_ext_notify_desktop::DesktopNotifyExtension::new(
            config.notifications.enabled_kinds.clone(),
        ))?;
    }
    builder.install(DefaultTuiExtension)?;
    Ok(())
}

pub(crate) fn install_builtin_tools(
    builder: &mut ExtensionRegistryBuilder,
    workspace: &Path,
    path_scope: roder_tools::ToolPathScope,
    command_shell: String,
) -> anyhow::Result<()> {
    builder.install(EchoToolsExtension)?;
    builder.install(BuiltinCodingToolsExtension {
        workspace: workspace.to_path_buf(),
        path_scope,
        command_shell,
    })?;
    #[cfg(feature = "design")]
    builder.install(DesignToolsExtension {
        workspace: workspace.to_path_buf(),
        path_scope,
    })?;
    Ok(())
}

#[cfg(feature = "zerolang")]
fn zerolang_config(config: &roder_config::ZerolangConfig) -> ZerolangConfig {
    ZerolangConfig {
        binary: config.binary.clone(),
        timeout_seconds: config.timeout_seconds,
        artifact_dir: config.artifact_dir.clone(),
    }
}

struct EchoToolsExtension;

impl RoderExtension for EchoToolsExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: "roder-ext-builtin-echo-tools".to_string(),
            name: "Built-in Echo Tools".to_string(),
            version: Version::new(0, 1, 0),
            api_version: "0.1.0".to_string(),
            description: Some("Offline echo tool provider".to_string()),
            provides: vec![ProvidedService::ToolProvider("builtin-echo".to_string())],
            required_capabilities: vec![],
        }
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.tool_contributor(roder_tools::echo_tool_contributor());
        Ok(())
    }
}

#[cfg(feature = "design")]
struct DesignToolsExtension {
    workspace: PathBuf,
    path_scope: roder_tools::ToolPathScope,
}

#[cfg(feature = "design")]
impl RoderExtension for DesignToolsExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: "roder-ext-builtin-design-tools".to_string(),
            name: "Design Tools".to_string(),
            version: Version::new(0, 1, 0),
            api_version: "0.1.0".to_string(),
            description: Some("Tools that read and edit .design documents".to_string()),
            provides: vec![ProvidedService::ToolProvider(
                "builtin-design-tools".to_string(),
            )],
            required_capabilities: vec![
                CapabilityRequest::new("fs.read.workspace"),
                CapabilityRequest::new("fs.write.workspace"),
            ],
        }
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.tool_contributor(Arc::new(
            roder_tools::DesignToolsContributor::new_with_path_scope(
                self.workspace.clone(),
                self.path_scope,
            )?,
        ));
        Ok(())
    }
}

struct BuiltinCodingToolsExtension {
    workspace: PathBuf,
    path_scope: roder_tools::ToolPathScope,
    command_shell: String,
}

impl RoderExtension for BuiltinCodingToolsExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: "roder-ext-builtin-coding-tools".to_string(),
            name: "Built-in Coding Tools".to_string(),
            version: Version::new(0, 1, 0),
            api_version: "0.1.0".to_string(),
            description: Some("Workspace file, search, patch, and command tools".to_string()),
            provides: vec![ProvidedService::ToolProvider(
                "builtin-coding-tools".to_string(),
            )],
            required_capabilities: vec![
                CapabilityRequest::new("fs.read.workspace"),
                CapabilityRequest::new("fs.write.workspace"),
                CapabilityRequest::new("process.spawn.shell"),
            ],
        }
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.tool_contributor(
            roder_tools::builtin_coding_tools_contributor_with_path_scope_and_shell(
                self.workspace.clone(),
                self.path_scope,
                self.command_shell.clone(),
            )?,
        );
        Ok(())
    }
}

struct DefaultTuiExtension;

impl RoderExtension for DefaultTuiExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: "roder-ext-default-tui".to_string(),
            name: "Default TUI Surfaces".to_string(),
            version: Version::new(0, 1, 0),
            api_version: "0.1.0".to_string(),
            description: Some("Built-in status line and command palette sources".to_string()),
            provides: built_in_tui_services(),
            required_capabilities: vec![],
        }
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        for segment in built_in_status_segments() {
            registry.status_segment(segment);
        }
        for source in built_in_palette_sources() {
            registry.palette_source(source);
        }
        Ok(())
    }
}

fn built_in_tui_services() -> Vec<ProvidedService> {
    built_in_status_segments()
        .into_iter()
        .map(|segment| ProvidedService::StatusSegment(segment.id))
        .chain(
            built_in_palette_sources()
                .into_iter()
                .map(|source| ProvidedService::PaletteSource(source.id)),
        )
        .collect()
}

fn built_in_palette_sources() -> Vec<PaletteSourceDescriptor> {
    [
        ("commands", "Commands", 100),
        ("threads", "Threads", 90),
        ("agents", "Agents", 80),
        ("models", "Models", 70),
        ("modes", "Modes", 60),
        ("workflow-imports", "Workflow Imports", 55),
        ("media", "Media", 50),
    ]
    .into_iter()
    .map(|(id, label, priority)| PaletteSourceDescriptor {
        id: id.to_string(),
        label: label.to_string(),
        priority,
    })
    .collect()
}
