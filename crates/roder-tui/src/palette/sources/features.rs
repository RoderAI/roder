use super::super::{PaletteAction, PaletteItem, StaticPaletteSource};

pub fn media_source() -> StaticPaletteSource {
    let mut entries = vec![
        (
            PaletteItem {
                id: "media-image".to_string(),
                title: "Generate image".to_string(),
                subtitle: Some(
                    "Use media_generate_image with the configured image provider".to_string(),
                ),
                keywords: vec![
                    "media".to_string(),
                    "imagegen".to_string(),
                    "artifact".to_string(),
                ],
                icon: Some('I'),
            },
            PaletteAction::InsertComposerText("/imagegen ".to_string()),
        ),
        (
            PaletteItem {
                id: "media-video".to_string(),
                title: "Generate video".to_string(),
                subtitle: Some("Use media_generate_video and save a Roder artifact".to_string()),
                keywords: vec![
                    "media".to_string(),
                    "videogen".to_string(),
                    "artifact".to_string(),
                ],
                icon: Some('V'),
            },
            PaletteAction::InsertComposerText("/videogen ".to_string()),
        ),
    ];
    for provider in roder_api::catalog::built_in_image_providers() {
        let default_model =
            roder_api::catalog::lookup_image_model(provider.id, provider.default_model);
        let model_label = default_model
            .map(|model| format!("{} ({})", model.display_name, model.id))
            .unwrap_or_else(|| provider.default_model.to_string());
        let mut keywords = vec![
            "media".to_string(),
            "imagegen".to_string(),
            provider.id.to_string(),
            provider.default_model.to_string(),
        ];
        if let Some(model) = default_model {
            keywords.push(model.display_name.to_ascii_lowercase());
        }
        entries.push((
            PaletteItem {
                id: format!("media-image-{}", provider.id),
                title: format!("Generate image: {}", provider.name),
                subtitle: Some(format!("media_generate_image via {model_label}")),
                keywords,
                icon: Some('I'),
            },
            PaletteAction::InsertComposerText(format!(
                "/imagegen --provider {} --model {} ",
                provider.id, provider.default_model
            )),
        ));
    }
    StaticPaletteSource::new("media", "Media", entries)
}

pub fn memories_source() -> StaticPaletteSource {
    StaticPaletteSource::new(
        "memories",
        "Memories",
        vec![
            (
                PaletteItem {
                    id: "memory-query".to_string(),
                    title: "Memory: query".to_string(),
                    subtitle: Some("Search project and global memories".to_string()),
                    keywords: vec!["memory".to_string(), "query".to_string()],
                    icon: Some('M'),
                },
                PaletteAction::InsertComposerText("/memory query ".to_string()),
            ),
            (
                PaletteItem {
                    id: "memory-save".to_string(),
                    title: "Memory: save".to_string(),
                    subtitle: Some("Save a project or global memory".to_string()),
                    keywords: vec!["memory".to_string(), "save".to_string()],
                    icon: Some('M'),
                },
                PaletteAction::InsertComposerText("/memory save ".to_string()),
            ),
            (
                PaletteItem {
                    id: "memory-providers".to_string(),
                    title: "Memory: providers".to_string(),
                    subtitle: Some("Select embedding provider and model".to_string()),
                    keywords: vec!["memory".to_string(), "embedding".to_string()],
                    icon: Some('M'),
                },
                PaletteAction::InsertComposerText("/memory providers list".to_string()),
            ),
        ],
    )
}

pub fn knowledge_source() -> StaticPaletteSource {
    StaticPaletteSource::new(
        "knowledge",
        "Knowledge",
        vec![
            (
                PaletteItem {
                    id: "knowledge-list".to_string(),
                    title: "Knowledge: list".to_string(),
                    subtitle: Some("Browse project knowledge documents".to_string()),
                    keywords: vec!["knowledge".to_string(), "list".to_string()],
                    icon: Some('K'),
                },
                PaletteAction::InsertComposerText("/knowledge list".to_string()),
            ),
            (
                PaletteItem {
                    id: "knowledge-search".to_string(),
                    title: "Knowledge: search".to_string(),
                    subtitle: Some(
                        "Search requirements, decisions, research, and notes".to_string(),
                    ),
                    keywords: vec!["knowledge".to_string(), "search".to_string()],
                    icon: Some('K'),
                },
                PaletteAction::InsertComposerText("/knowledge search ".to_string()),
            ),
            (
                PaletteItem {
                    id: "knowledge-read".to_string(),
                    title: "Knowledge: read".to_string(),
                    subtitle: Some("Read a knowledge document by id".to_string()),
                    keywords: vec!["knowledge".to_string(), "read".to_string()],
                    icon: Some('K'),
                },
                PaletteAction::InsertComposerText("/knowledge read ".to_string()),
            ),
        ],
    )
}

pub fn remote_source() -> StaticPaletteSource {
    StaticPaletteSource::new(
        "remote",
        "Remote",
        vec![(
            PaletteItem {
                id: "remote-control".to_string(),
                title: "Remote control".to_string(),
                subtitle: Some("Open the remote app-server pairing panel".to_string()),
                keywords: vec![
                    "remote".to_string(),
                    "phone".to_string(),
                    "pairing".to_string(),
                    "websocket".to_string(),
                ],
                icon: Some('R'),
            },
            PaletteAction::InsertComposerText("/remote".to_string()),
        )],
    )
}

pub fn chrome_source() -> StaticPaletteSource {
    StaticPaletteSource::new(
        "chrome",
        "Chrome",
        vec![
            (
                PaletteItem {
                    id: "chrome-pair".to_string(),
                    title: "Chrome: pair browser (1-click)".to_string(),
                    subtitle: Some(
                        "Start pairing and open the auto-connect URL in your browser".to_string(),
                    ),
                    keywords: vec![
                        "chrome".to_string(),
                        "pair".to_string(),
                        "connect".to_string(),
                        "browser".to_string(),
                        "extension".to_string(),
                        "setup".to_string(),
                    ],
                    icon: Some('C'),
                },
                PaletteAction::ChromePair,
            ),
            (
                PaletteItem {
                    id: "chrome-panel".to_string(),
                    title: "Chrome browser plugin".to_string(),
                    subtitle: Some(
                        "Connect, set up, and control the Roder Chrome extension".to_string(),
                    ),
                    keywords: vec![
                        "chrome".to_string(),
                        "browser".to_string(),
                        "extension".to_string(),
                        "plugin".to_string(),
                        "pair".to_string(),
                        "debug".to_string(),
                        "status".to_string(),
                    ],
                    icon: Some('C'),
                },
                PaletteAction::OpenChromePanel,
            ),
        ],
    )
}

pub fn roadmap_source() -> StaticPaletteSource {
    StaticPaletteSource::new(
        "roadmaps",
        "Roadmaps",
        vec![
            (
                PaletteItem {
                    id: "roadmap-open".to_string(),
                    title: "Roadmaps: open manager".to_string(),
                    subtitle: Some("Open document-first roadmapping mode".to_string()),
                    keywords: vec![
                        "roadmap".to_string(),
                        "plan".to_string(),
                        "planning".to_string(),
                    ],
                    icon: Some('R'),
                },
                PaletteAction::OpenRoadmapMode,
            ),
            (
                PaletteItem {
                    id: "roadmap-command".to_string(),
                    title: "Roadmaps: open specific plan".to_string(),
                    subtitle: Some("Seed /roadmap so you can add a roadmap/*.md path".to_string()),
                    keywords: vec![
                        "roadmap".to_string(),
                        "plan".to_string(),
                        "file".to_string(),
                    ],
                    icon: Some('R'),
                },
                PaletteAction::InsertComposerText("/roadmap ".to_string()),
            ),
        ],
    )
}
