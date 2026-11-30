use roder_api::marketplace::MarketplaceDescriptor;
use roder_protocol::CommandDescriptor;

use super::super::{PaletteAction, PaletteItem, StaticPaletteSource};

pub fn command_source(commands: &[CommandDescriptor]) -> StaticPaletteSource {
    StaticPaletteSource::new(
        "commands",
        "Commands",
        commands
            .iter()
            .map(|command| {
                (
                    PaletteItem {
                        id: command.name.clone(),
                        title: format!("/{}", command.name),
                        subtitle: command.description.clone().or_else(|| {
                            command
                                .argument_hint
                                .as_ref()
                                .map(|hint| format!("Arguments: {hint}"))
                        }),
                        keywords: vec![command.source.clone()]
                            .into_iter()
                            .chain(command.model.clone())
                            .chain(command.agent.clone())
                            .collect(),
                        icon: Some('/'),
                    },
                    PaletteAction::SendCommand(command.name.clone()),
                )
            })
            .collect(),
    )
}

pub fn workflow_import_source() -> StaticPaletteSource {
    StaticPaletteSource::new(
        "workflow-imports",
        "Workflow Imports",
        vec![
            (
                PaletteItem {
                    id: "workflow-scan".to_string(),
                    title: "Workflow: scan repository".to_string(),
                    subtitle: Some(
                        "Detect AGENTS.md, skills, MCP, hooks, commands, and plugins".to_string(),
                    ),
                    keywords: vec![
                        "workflow".to_string(),
                        "import".to_string(),
                        "agents".to_string(),
                        "mcp".to_string(),
                    ],
                    icon: Some('W'),
                },
                PaletteAction::InsertComposerText(
                    "Scan this repository for workflow imports and show a preview.".to_string(),
                ),
            ),
            (
                PaletteItem {
                    id: "workflow-preview".to_string(),
                    title: "Workflow: import preview".to_string(),
                    subtitle: Some(
                        "Review source attribution, conflicts, and approval-gated side effects"
                            .to_string(),
                    ),
                    keywords: vec![
                        "workflow".to_string(),
                        "preview".to_string(),
                        "hooks".to_string(),
                        "skills".to_string(),
                    ],
                    icon: Some('W'),
                },
                PaletteAction::InsertComposerText(
                    "Show the workflow import preview with conflicts and redacted values."
                        .to_string(),
                ),
            ),
            (
                PaletteItem {
                    id: "workflow-enable".to_string(),
                    title: "Workflow: enable import".to_string(),
                    subtitle: Some(
                        "Enable a selected passive import or approval-gated item by id".to_string(),
                    ),
                    keywords: vec![
                        "workflow".to_string(),
                        "enable".to_string(),
                        "import".to_string(),
                    ],
                    icon: Some('W'),
                },
                PaletteAction::InsertComposerText(
                    "Enable workflow import ITEM_ID after showing any required approvals."
                        .to_string(),
                ),
            ),
            (
                PaletteItem {
                    id: "workflow-refresh-remove".to_string(),
                    title: "Workflow: refresh or remove".to_string(),
                    subtitle: Some(
                        "Refresh stale imports or remove an enabled workflow item".to_string(),
                    ),
                    keywords: vec![
                        "workflow".to_string(),
                        "refresh".to_string(),
                        "remove".to_string(),
                        "ignore".to_string(),
                    ],
                    icon: Some('W'),
                },
                PaletteAction::InsertComposerText(
                    "Refresh workflow imports and offer ignore or remove actions for stale items."
                        .to_string(),
                ),
            ),
        ],
    )
}

pub fn marketplace_source(marketplaces: &[MarketplaceDescriptor]) -> StaticPaletteSource {
    let mut entries = vec![
        (
            PaletteItem {
                id: "marketplaces-install-all-defaults".to_string(),
                title: "Install all default marketplaces".to_string(),
                subtitle: Some("Claude, Cursor, and Codex marketplace metadata".to_string()),
                keywords: vec![
                    "marketplace".to_string(),
                    "plugins".to_string(),
                    "claude".to_string(),
                    "cursor".to_string(),
                    "codex".to_string(),
                ],
                icon: Some('◆'),
            },
            PaletteAction::InsertComposerText("/marketplace install-default all".to_string()),
        ),
        (
            PaletteItem {
                id: "marketplaces-install-claude-default".to_string(),
                title: "Install Claude marketplace".to_string(),
                subtitle: Some("Add Anthropic Claude Plugins Official metadata".to_string()),
                keywords: vec![
                    "marketplace".to_string(),
                    "plugins".to_string(),
                    "claude".to_string(),
                    "anthropic".to_string(),
                ],
                icon: Some('C'),
            },
            PaletteAction::InsertComposerText("/marketplace install-default anthropic".to_string()),
        ),
        (
            PaletteItem {
                id: "marketplaces-install-cursor-default".to_string(),
                title: "Install Cursor marketplace".to_string(),
                subtitle: Some("Add Cursor marketplace metadata".to_string()),
                keywords: vec![
                    "marketplace".to_string(),
                    "plugins".to_string(),
                    "cursor".to_string(),
                ],
                icon: Some('C'),
            },
            PaletteAction::InsertComposerText("/marketplace install-default cursor".to_string()),
        ),
        (
            PaletteItem {
                id: "marketplaces-install-codex-default".to_string(),
                title: "Install Codex marketplace".to_string(),
                subtitle: Some("Add Codex plugin directory metadata".to_string()),
                keywords: vec![
                    "marketplace".to_string(),
                    "plugins".to_string(),
                    "codex".to_string(),
                    "openai".to_string(),
                ],
                icon: Some('C'),
            },
            PaletteAction::InsertComposerText("/marketplace install-default codex".to_string()),
        ),
        (
            PaletteItem {
                id: "marketplaces-add-custom".to_string(),
                title: "Add custom marketplace".to_string(),
                subtitle: Some("Seed marketplace add with id, kind, and source".to_string()),
                keywords: vec![
                    "marketplace".to_string(),
                    "custom".to_string(),
                    "add".to_string(),
                    "github".to_string(),
                    "local".to_string(),
                ],
                icon: Some('+'),
            },
            PaletteAction::InsertComposerText(
                "/marketplace add <id> --kind auto --github owner/repo".to_string(),
            ),
        ),
        (
            PaletteItem {
                id: "marketplaces-browse-plugins".to_string(),
                title: "Browse installable plugins".to_string(),
                subtitle: Some("Open the plugin marketplace browser".to_string()),
                keywords: vec![
                    "marketplace".to_string(),
                    "plugin".to_string(),
                    "install".to_string(),
                    "browse".to_string(),
                ],
                icon: Some('P'),
            },
            PaletteAction::OpenPluginBrowser,
        ),
        (
            PaletteItem {
                id: "marketplaces-search".to_string(),
                title: "Search plugin marketplaces".to_string(),
                subtitle: Some(
                    "List de-duplicated plugin results across installed marketplaces".to_string(),
                ),
                keywords: vec![
                    "marketplace".to_string(),
                    "plugin".to_string(),
                    "dedupe".to_string(),
                    "search".to_string(),
                ],
                icon: Some('⌕'),
            },
            PaletteAction::InsertComposerText("/marketplace search ".to_string()),
        ),
        (
            PaletteItem {
                id: "marketplaces-remove".to_string(),
                title: "Remove marketplace".to_string(),
                subtitle: Some(
                    "Remove a custom marketplace or disable a baked-in default".to_string(),
                ),
                keywords: vec![
                    "marketplace".to_string(),
                    "remove".to_string(),
                    "disable".to_string(),
                    "custom".to_string(),
                ],
                icon: Some('-'),
            },
            PaletteAction::InsertComposerText("/marketplace remove <marketplace-id>".to_string()),
        ),
        (
            PaletteItem {
                id: "plugins-preview-install".to_string(),
                title: "Preview plugin install".to_string(),
                subtitle: Some("Show source, component hints, capabilities, and risk".to_string()),
                keywords: vec![
                    "plugin".to_string(),
                    "preview".to_string(),
                    "install".to_string(),
                    "marketplace".to_string(),
                ],
                icon: Some('P'),
            },
            PaletteAction::InsertComposerText(
                "/plugin preview <marketplace-id> <plugin-id>".to_string(),
            ),
        ),
        (
            PaletteItem {
                id: "plugins-install-selected".to_string(),
                title: "Install selected plugin variant".to_string(),
                subtitle: Some("Install one marketplace/provider variant".to_string()),
                keywords: vec![
                    "plugin".to_string(),
                    "install".to_string(),
                    "variant".to_string(),
                    "marketplace".to_string(),
                ],
                icon: Some('I'),
            },
            PaletteAction::InsertComposerText(
                "/plugin install <marketplace-id> <plugin-id>".to_string(),
            ),
        ),
        (
            PaletteItem {
                id: "plugins-install-all-variants".to_string(),
                title: "Install all plugin variants".to_string(),
                subtitle: Some("Install every provider copy for a de-duped plugin row".to_string()),
                keywords: vec![
                    "plugin".to_string(),
                    "install".to_string(),
                    "all".to_string(),
                    "variants".to_string(),
                ],
                icon: Some('A'),
            },
            PaletteAction::InsertComposerText(
                "/plugin install-all <marketplace-id> <plugin-id>".to_string(),
            ),
        ),
        (
            PaletteItem {
                id: "plugins-list-installed".to_string(),
                title: "List installed plugins".to_string(),
                subtitle: Some("Show installed plugin variants and cache paths".to_string()),
                keywords: vec![
                    "plugin".to_string(),
                    "installed".to_string(),
                    "list".to_string(),
                    "cache".to_string(),
                ],
                icon: Some('L'),
            },
            PaletteAction::InsertComposerText("/plugin list".to_string()),
        ),
        (
            PaletteItem {
                id: "plugins-disable-installed".to_string(),
                title: "Disable installed plugin".to_string(),
                subtitle: Some(
                    "Deactivate an installed variant without deleting cache data".to_string(),
                ),
                keywords: vec![
                    "plugin".to_string(),
                    "disable".to_string(),
                    "installed".to_string(),
                    "variant".to_string(),
                ],
                icon: Some('D'),
            },
            PaletteAction::InsertComposerText("/plugin disable <variant-key>".to_string()),
        ),
        (
            PaletteItem {
                id: "plugins-uninstall-installed".to_string(),
                title: "Uninstall plugin".to_string(),
                subtitle: Some("Remove an installed variant record".to_string()),
                keywords: vec![
                    "plugin".to_string(),
                    "uninstall".to_string(),
                    "remove".to_string(),
                    "installed".to_string(),
                ],
                icon: Some('-'),
            },
            PaletteAction::InsertComposerText("/plugin uninstall <variant-key>".to_string()),
        ),
    ];

    entries.extend(marketplaces.iter().map(|marketplace| {
        (
            PaletteItem {
                id: format!("marketplace-{}", marketplace.id),
                title: format!("Marketplace: {}", marketplace.display_name),
                subtitle: Some(format!(
                    "{} · {:?} · {:?}",
                    marketplace.id, marketplace.kind, marketplace.state
                )),
                keywords: vec![
                    "marketplace".to_string(),
                    "plugins".to_string(),
                    marketplace.id.clone(),
                    marketplace.display_name.clone(),
                    format!("{:?}", marketplace.kind).to_ascii_lowercase(),
                ],
                icon: Some('◇'),
            },
            PaletteAction::InsertComposerText(format!("/marketplace refresh {}", marketplace.id)),
        )
    }));

    StaticPaletteSource::new("marketplaces", "Marketplaces", entries)
}
