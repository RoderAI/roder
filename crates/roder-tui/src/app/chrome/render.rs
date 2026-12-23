use super::*;

#[derive(Debug, serde::Deserialize)]
pub(super) struct ChromeTabsResult {
    #[serde(default)]
    pub(super) tabs: Vec<ChromeTab>,
}

/// Render a single tab as plain, untrusted display text. Titles and URLs come
/// from the browser, so they are truncated and never treated as commands.
pub(super) fn chrome_tab_label(tab: &ChromeTab) -> String {
    let title = tab
        .title
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("(untitled)");
    let url = tab.url.as_deref().unwrap_or("");
    let label = if url.is_empty() {
        title.to_string()
    } else {
        format!("{title} — {url}")
    };
    truncate(&label, 90)
}

pub(super) fn chrome_status_summary(status: &ChromeStatus) -> String {
    let mut lines = vec![
        format!(
            "Chrome: {}",
            if status.connected {
                "connected"
            } else {
                "not connected"
            }
        ),
        format!(
            "Clients: {}  ·  enabled: {}  ·  mode: {}",
            status.client_count,
            if status.enabled { "yes" } else { "no" },
            status.mode.as_str()
        ),
    ];
    if let Some(addr) = status.remote_addr.as_ref() {
        lines.push(format!("Remote: {addr}"));
    }
    if !status.capabilities.is_empty() {
        lines.push(format!("Capabilities: {}", status.capabilities.join(", ")));
    }
    if let Some(tab) = status.active_tab.as_ref() {
        lines.push(format!("Active tab: {}", chrome_tab_label(tab)));
    }
    if let Some(err) = status.last_error.as_ref() {
        lines.push(format!("Last error: {err}"));
    }
    lines.join("\n")
}

/// Open the pairing page. The extension belongs to the Chrome on this machine,
/// which is where the browser tools run. Spawned without waiting so the TUI
/// never blocks; output is ignored.
pub(super) fn open_url_in_browser(url: &str) {
    let _ = crate::browser::open_url_on_this_machine(url);
}

pub(super) fn render_chrome_panel(
    f: &mut Frame<'_>,
    area: Rect,
    state: &ChromePanelState,
    remote: &super::super::remote::RemotePanelSnapshot,
    theme: Theme,
    mouse: &mut MouseLayer,
) {
    let dialog_area = chrome_dialog_rect(area);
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
            " Chrome browser plugin (p pair · o open · e enable · d disable · m mode · r reconnect · t tabs · Esc close) ",
            theme.accent(),
        ));
    let inner = block.inner(dialog_area);
    f.render_widget(block, dialog_area);

    mouse.modal(
        f,
        dialog_area,
        theme,
        "chrome",
        Dismiss::Outside(MouseAction::key(KeyCode::Esc)),
    );
    let title = Rect {
        height: 1,
        ..dialog_area
    };
    mouse.keys(
        f.buffer_mut(),
        title,
        &[
            ("p pair", KeyCode::Char('p')),
            ("o open", KeyCode::Char('o')),
            ("e enable", KeyCode::Char('e')),
            ("d disable", KeyCode::Char('d')),
            ("m mode", KeyCode::Char('m')),
            ("r reconnect", KeyCode::Char('r')),
            ("t tabs", KeyCode::Char('t')),
            ("Esc close", KeyCode::Esc),
        ],
    );

    let lines = chrome_panel_lines(state, remote, theme);
    register_tabs(state, &lines, inner, mouse);
    f.render_widget(
        Paragraph::new(Text::from(lines))
            .style(theme.dialog_surface())
            .wrap(Wrap { trim: false }),
        inner,
    );
}

/// Clicking a tab does what its number key does.
fn register_tabs(state: &ChromePanelState, lines: &[Line<'_>], area: Rect, mouse: &mut MouseLayer) {
    let Some(tabs) = &state.tabs else {
        return;
    };
    let Some(heading) = lines
        .iter()
        .position(|line| line.to_string() == format!("Tabs ({})", tabs.count))
    else {
        return;
    };
    let mut y = area.y;
    for (index, line) in lines.iter().enumerate() {
        let height = wrapped_rows(line, area.width);
        if y.saturating_add(height) > area.bottom() {
            return;
        }
        if let Some(tab) = index.checked_sub(heading + 1)
            && tab < tabs.ids.len()
            && let Some(digit) = char::from_digit(tab as u32 + 1, 10)
        {
            mouse.button(
                Rect::new(area.x, y, area.width, height),
                MouseAction::key(KeyCode::Char(digit)),
            );
        }
        y += height;
    }
}

fn chrome_panel_lines<'a>(
    state: &ChromePanelState,
    remote: &super::super::remote::RemotePanelSnapshot,
    theme: Theme,
) -> Vec<Line<'a>> {
    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled("Connection", theme.accent())));
    match state.status.as_ref() {
        Some(status) => {
            lines.push(kv(
                "Connected",
                if status.connected { "yes" } else { "no" },
                theme,
            ));
            lines.push(kv("Clients", &status.client_count.to_string(), theme));
            if let Some(addr) = status.remote_addr.as_ref() {
                lines.push(kv("Remote addr", addr, theme));
            }
            if let Some(browser) = status.browser.as_ref() {
                lines.push(kv(
                    "Browser",
                    &format!("{} ({})", browser.name, browser.kind),
                    theme,
                ));
            }
            lines.push(kv(
                "Enabled",
                if status.enabled { "yes" } else { "no" },
                theme,
            ));
            lines.push(kv("Mode", status.mode.as_str(), theme));
            let caps = if status.capabilities.is_empty() {
                "none".to_string()
            } else {
                status.capabilities.join(", ")
            };
            lines.push(kv("Capabilities", &caps, theme));
            match status.active_tab.as_ref() {
                Some(tab) => lines.push(kv("Active tab", &chrome_tab_label(tab), theme)),
                None => lines.push(kv("Active tab", "none", theme)),
            }
        }
        None => {
            lines.push(Line::from(Span::styled(
                "Status unavailable.",
                theme.muted(),
            )));
        }
    }

    if let Some(tabs) = state.tabs.as_ref() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!("Tabs ({})", tabs.count),
            theme.accent(),
        )));
        if tabs.titles.is_empty() {
            lines.push(Line::from(Span::styled("(no tabs)", theme.muted())));
        } else {
            for (number, title) in (1..).zip(&tabs.titles) {
                lines.push(Line::from(vec![
                    Span::styled(format!("{number} "), theme.subtle()),
                    Span::styled(title.clone(), theme.text()),
                ]));
            }
        }
    }

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled("Pairing", theme.accent())));
    if let Some(pair_url) = remote.pair_url.as_ref() {
        lines.push(Line::from(vec![
            Span::styled("1-click pair URL (press o): ", theme.accent_soft()),
            Span::styled(pair_url.clone(), theme.text()),
        ]));
    }
    for line in render_remote_panel_lines(remote) {
        lines.push(Line::from(Span::styled(line, theme.text())));
    }

    if let Some(err) = state.last_error.as_ref() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(err.clone(), theme.error())));
    }
    let _ = state.selected;
    lines
}

fn kv<'a>(key: &str, value: &str, theme: Theme) -> Line<'a> {
    Line::from(vec![
        Span::styled(format!("{key}: "), theme.accent_soft()),
        Span::styled(value.to_string(), theme.text()),
    ])
}

fn chrome_dialog_rect(area: Rect) -> Rect {
    let width = ((area.width as u32 * 80) / 100).max(40) as u16;
    let height = ((area.height as u32 * 80) / 100).max(12) as u16;
    Rect {
        x: area.x + area.width.saturating_sub(width.min(area.width)) / 2,
        y: area.y + area.height.saturating_sub(height.min(area.height)) / 2,
        width: width.min(area.width),
        height: height.min(area.height),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_cycles_observe_assist_control() {
        assert_eq!(
            next_chrome_mode(ChromePermissionMode::Observe),
            ChromePermissionMode::Assist
        );
        assert_eq!(
            next_chrome_mode(ChromePermissionMode::Assist),
            ChromePermissionMode::Control
        );
        assert_eq!(
            next_chrome_mode(ChromePermissionMode::Control),
            ChromePermissionMode::Observe
        );
    }

    #[test]
    fn tab_label_is_plain_truncated_text() {
        let tab = ChromeTab {
            id: 1,
            window_id: None,
            title: Some("Example".to_string()),
            url: Some("https://example.com".to_string()),
            fav_icon_url: None,
            active: true,
        };
        let label = chrome_tab_label(&tab);
        assert!(label.contains("Example"));
        assert!(label.contains("https://example.com"));
    }

    #[test]
    fn tab_label_falls_back_for_blank_title() {
        let tab = ChromeTab {
            id: 1,
            window_id: None,
            title: Some("   ".to_string()),
            url: None,
            fav_icon_url: None,
            active: false,
        };
        assert_eq!(chrome_tab_label(&tab), "(untitled)");
    }

    #[test]
    fn status_summary_includes_mode_and_connection() {
        let status = ChromeStatus {
            connected: true,
            client_count: 2,
            enabled: true,
            capabilities: vec!["tabs.list".to_string()],
            mode: ChromePermissionMode::Control,
            ..Default::default()
        };
        let summary = chrome_status_summary(&status);
        assert!(summary.contains("connected"));
        assert!(summary.contains("control"));
        assert!(summary.contains("tabs.list"));
    }
}
