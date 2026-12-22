use super::*;

pub(in crate::app) fn render_plugin_browser(
    f: &mut Frame<'_>,
    area: Rect,
    state: &mut PluginBrowserState,
    theme: Theme,
    mouse: &mut MouseLayer,
) {
    let dialog_area = ninety_percent_rect(area);
    f.render_widget(Clear, dialog_area);

    let borders = if theme.borders_visible {
        Borders::ALL
    } else {
        Borders::NONE
    };
    let block = Block::default()
        .borders(borders)
        .border_type(theme.border_type)
        .border_style(theme.dialog())
        .style(theme.dialog_surface())
        .title(Span::styled(
            " Install plugins (Enter install, A install all variants, Esc close) ",
            theme.accent(),
        ));
    let inner = block.inner(dialog_area);
    f.render_widget(block, dialog_area);

    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(32),
            Constraint::Length(1),
            Constraint::Percentage(67),
        ])
        .split(inner);
    mouse.modal(
        f,
        dialog_area,
        theme,
        "plugins",
        Dismiss::Outside(MouseAction::key(KeyCode::Esc)),
    );
    render_plugin_list(f, columns[0], state, theme, mouse);
    render_plugin_details(f, columns[2], state, theme, mouse);
}

fn render_plugin_list(
    f: &mut Frame<'_>,
    area: Rect,
    state: &mut PluginBrowserState,
    theme: Theme,
    mouse: &mut MouseLayer,
) {
    let block = panel_block(" Plugins ", theme);
    let inner = block.inner(area);
    f.render_widget(block, area);

    let items = if state.plugins.is_empty() {
        vec![ListItem::new(Line::from(Span::styled(
            "No installable plugins found",
            theme.muted(),
        )))]
    } else {
        state
            .plugins
            .iter()
            .map(|plugin| {
                let width = inner.width.saturating_sub(4).max(8) as usize;
                let installed = if plugin.installed_variants.is_empty() {
                    " "
                } else {
                    "✓"
                };
                ListItem::new(vec![
                    Line::from(vec![
                        Span::styled(format!("{installed} "), theme.subtle()),
                        Span::styled(truncate(&plugin.display_name, width), theme.text()),
                    ]),
                    Line::from(Span::styled(
                        format!(
                            "{} variants · {}",
                            plugin.variants.len(),
                            plugin.identity_key.canonical_slug
                        ),
                        theme.muted(),
                    )),
                ])
            })
            .collect()
    };

    let list = List::new(items)
        .style(theme.dialog_surface())
        .highlight_style(theme.selected())
        .highlight_symbol("› ");
    f.render_stateful_widget(list, inner, &mut state.list_state);
    mouse.list(
        inner,
        MenuList::Plugins,
        state.list_state.offset(),
        state.plugins.len(),
        |_| 2,
    );
}

fn render_plugin_details(
    f: &mut Frame<'_>,
    area: Rect,
    state: &PluginBrowserState,
    theme: Theme,
    mouse: &mut MouseLayer,
) {
    let block = panel_block(" Details ", theme);
    let inner = block.inner(area);
    f.render_widget(block, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(8),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(inner);
    let detail = match state.selected_plugin() {
        Some(plugin) => plugin_detail_text(plugin, theme),
        None => Text::from(Line::from(Span::styled(
            status_text(&state.status),
            theme.muted(),
        ))),
    };
    f.render_widget(
        Paragraph::new(detail)
            .style(theme.dialog_surface())
            .wrap(Wrap { trim: true }),
        chunks[0],
    );
    f.render_widget(status_line(&state.status, theme), chunks[1]);
    f.render_widget(action_line(state.selected_plugin(), theme), chunks[2]);
    mouse.keys(
        f.buffer_mut(),
        chunks[2],
        &[
            (" Install now ", KeyCode::Enter),
            (" Reinstall selected ", KeyCode::Enter),
            ("A all variants", KeyCode::Char('a')),
            ("Esc close", KeyCode::Esc),
        ],
    );
}

fn panel_block(title: &'static str, theme: Theme) -> Block<'static> {
    let borders = if theme.borders_visible {
        Borders::ALL
    } else {
        Borders::NONE
    };
    Block::default()
        .borders(borders)
        .border_type(theme.border_type)
        .border_style(theme.dialog())
        .style(theme.dialog_surface())
        .title(Span::styled(title, theme.accent_soft()))
}

pub(super) fn plugin_detail_text(plugin: &DedupedMarketplacePlugin, theme: Theme) -> Text<'static> {
    let mut lines = vec![
        Line::from(Span::styled(plugin.display_name.clone(), theme.strong())),
        Line::from(Span::styled(
            plugin
                .description
                .clone()
                .unwrap_or_else(|| "No description provided.".to_string()),
            theme.text(),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled("Identity ", theme.accent_soft()),
            Span::styled(plugin.identity_key.canonical_slug.clone(), theme.muted()),
        ]),
        Line::from(vec![
            Span::styled("Installed variants ", theme.accent_soft()),
            Span::styled(plugin.installed_variants.len().to_string(), theme.muted()),
        ]),
        Line::from(vec![
            Span::styled("Recommended ", theme.accent_soft()),
            Span::styled(
                plugin
                    .recommended_variant_key
                    .clone()
                    .unwrap_or_else(|| "none".to_string()),
                theme.muted(),
            ),
        ]),
        Line::from(""),
        Line::from(Span::styled("Variants", theme.accent())),
    ];
    lines.extend(plugin.variants.iter().map(|variant| {
        let key = variant_key_for(variant);
        let installed = plugin.installed_variants.contains(&key);
        Line::from(vec![
            Span::styled(if installed { "✓ " } else { "• " }, theme.subtle()),
            Span::styled(format!("{:?}", variant.kind), theme.text()),
            Span::styled(format!("  {}", variant.marketplace_id), theme.muted()),
            Span::styled(
                format!("  {}", risk_label(&variant.risk)),
                risk_style(&variant.risk, theme),
            ),
            Span::styled(format!("  {}", variant.plugin_id), theme.subtle()),
        ])
    }));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled("Selected preview", theme.accent())));
    if let Some(variant) = plugin.variants.first() {
        lines.push(Line::from(vec![
            Span::styled("Source ", theme.accent_soft()),
            Span::styled(source_label(&variant.source), theme.muted()),
        ]));
        lines.push(Line::from(vec![
            Span::styled("Components ", theme.accent_soft()),
            Span::styled(component_label(variant), theme.muted()),
        ]));
        lines.push(Line::from(vec![
            Span::styled("Capabilities ", theme.accent_soft()),
            Span::styled(capability_label(variant), theme.muted()),
        ]));
        lines.push(Line::from(vec![
            Span::styled("Posture ", theme.accent_soft()),
            Span::styled(risk_label(&variant.risk), risk_style(&variant.risk, theme)),
        ]));
    }
    if !plugin.related_candidates.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Related candidates",
            theme.accent(),
        )));
        lines.extend(plugin.related_candidates.iter().map(|variant| {
            Line::from(vec![
                Span::styled("• ", theme.subtle()),
                Span::styled(format!("{:?}", variant.kind), theme.text()),
                Span::styled(format!("  {}", variant.marketplace_id), theme.muted()),
                Span::styled(format!("  {}", variant.plugin_id), theme.subtle()),
            ])
        }));
    }
    Text::from(lines)
}

fn status_line(status: &PluginBrowserStatus, theme: Theme) -> Paragraph<'static> {
    let style = match status {
        PluginBrowserStatus::Error(_) => theme.error(),
        PluginBrowserStatus::ConfirmInstallAll(_) => theme.error(),
        PluginBrowserStatus::Installed(_) => theme.accent_soft(),
        PluginBrowserStatus::Ready | PluginBrowserStatus::Empty => theme.muted(),
    };
    Paragraph::new(Line::from(Span::styled(status_text(status), style)))
        .style(theme.dialog_surface())
}

pub(super) fn status_text(status: &PluginBrowserStatus) -> String {
    match status {
        PluginBrowserStatus::Ready => {
            "Choose a plugin. Enter installs the first available variant.".to_string()
        }
        PluginBrowserStatus::Empty => {
            "No plugins found. Install or refresh marketplaces first.".to_string()
        }
        PluginBrowserStatus::Error(message) => message.clone(),
        PluginBrowserStatus::Installed(message) => message.clone(),
        PluginBrowserStatus::ConfirmInstallAll(message) => message.clone(),
    }
}

fn action_line(plugin: Option<&DedupedMarketplacePlugin>, theme: Theme) -> Paragraph<'static> {
    let install_label = if plugin.is_some_and(|plugin| !plugin.installed_variants.is_empty()) {
        " Reinstall selected "
    } else {
        " Install now "
    };
    Paragraph::new(Line::from(vec![
        chip(install_label, plugin.is_some(), theme),
        Span::styled("  Enter", theme.dialog_key()),
        Span::styled(" selected variant   ", theme.muted()),
        Span::styled("A", theme.dialog_key()),
        Span::styled(" all variants   ", theme.muted()),
        Span::styled("Esc", theme.dialog_key()),
        Span::styled(" close", theme.muted()),
    ]))
    .style(theme.dialog_surface())
}

fn chip(label: &'static str, enabled: bool, theme: Theme) -> Span<'static> {
    if enabled {
        Span::styled(label, theme.dialog_key())
    } else {
        Span::styled(label, theme.muted())
    }
}

fn risk_label(risk: &MarketplacePluginRisk) -> &'static str {
    match risk {
        MarketplacePluginRisk::Passive => "passive",
        MarketplacePluginRisk::ReadsWorkspace => "reads workspace",
        MarketplacePluginRisk::StartsProcess => "starts process",
        MarketplacePluginRisk::RunsHook => "runs hook",
        MarketplacePluginRisk::Unknown => "unknown risk",
    }
}

fn risk_style(risk: &MarketplacePluginRisk, theme: Theme) -> ratatui::style::Style {
    match risk {
        MarketplacePluginRisk::Passive => theme.muted(),
        MarketplacePluginRisk::ReadsWorkspace => theme.shell(),
        MarketplacePluginRisk::StartsProcess
        | MarketplacePluginRisk::RunsHook
        | MarketplacePluginRisk::Unknown => theme.error(),
    }
}

fn source_label(source: &roder_api::marketplace::PluginSource) -> String {
    match source {
        roder_api::marketplace::PluginSource::MarketplacePath {
            marketplace_id,
            path,
        } => format!("{marketplace_id}/{path}"),
        roder_api::marketplace::PluginSource::Git { url, path, .. } => path
            .as_ref()
            .map(|path| format!("{url}:{path}"))
            .unwrap_or_else(|| url.clone()),
        roder_api::marketplace::PluginSource::Http { url, .. } => url.clone(),
        roder_api::marketplace::PluginSource::Npm { package, version } => version
            .as_ref()
            .map(|version| format!("{package}@{version}"))
            .unwrap_or_else(|| package.clone()),
        roder_api::marketplace::PluginSource::LocalPath { path } => path.clone(),
        roder_api::marketplace::PluginSource::Unsupported { .. } => "unsupported".to_string(),
    }
}

fn component_label(variant: &MarketplacePluginVariant) -> String {
    let hints = &variant.component_hints;
    let mut labels = Vec::new();
    if hints.skills {
        labels.push("skills");
    }
    if hints.commands {
        labels.push("commands");
    }
    if hints.agents {
        labels.push("agents");
    }
    if hints.mcp_servers {
        labels.push("mcp");
    }
    if hints.hooks {
        labels.push("hooks");
    }
    if hints.apps {
        labels.push("apps");
    }
    if hints.lsp_servers {
        labels.push("lsp");
    }
    if hints.rules {
        labels.push("rules");
    }
    if hints.assets {
        labels.push("assets");
    }
    if labels.is_empty() {
        "none".to_string()
    } else {
        labels.join(", ")
    }
}

fn capability_label(variant: &MarketplacePluginVariant) -> String {
    if variant.capability_hints.is_empty() {
        "none".to_string()
    } else {
        variant.capability_hints.join(", ")
    }
}

pub(super) fn variant_key_for(variant: &MarketplacePluginVariant) -> String {
    variant_key(&variant.marketplace_id, &variant.plugin_id)
}

pub(super) fn ninety_percent_rect(area: Rect) -> Rect {
    let width = ((area.width as u32 * 90) / 100).max(40) as u16;
    let height = ((area.height as u32 * 90) / 100).max(12) as u16;
    Rect {
        x: area.x + area.width.saturating_sub(width.min(area.width)) / 2,
        y: area.y + area.height.saturating_sub(height.min(area.height)) / 2,
        width: width.min(area.width),
        height: height.min(area.height),
    }
}
