use super::*;

#[derive(Debug, Default)]
pub(in crate::app) struct TuiUserConfig {
    pub(in crate::app) spinner: Option<String>,
    pub(in crate::app) stream_animation: Option<String>,
    pub(in crate::app) keymap: crate::keymap::Keymap,
    pub(in crate::app) keymap_warnings: Vec<String>,
    pub(in crate::app) scroll_acceleration: Option<TuiScrollAccelerationConfig>,
    pub(in crate::app) scroll_speed: Option<f32>,
    pub(in crate::app) smooth_scroll: Option<bool>,
    pub(in crate::app) timeline: Option<TuiTimelineConfig>,
    pub(in crate::app) voice: Option<VoiceConfig>,
}

#[derive(Debug, Clone, Copy, Default)]
pub(in crate::app) struct TuiScrollAccelerationConfig {
    pub(in crate::app) enabled: Option<bool>,
}

#[derive(Debug, Clone, Copy, Default)]
pub(in crate::app) struct TuiTimelineConfig {
    pub(in crate::app) message_folding: Option<bool>,
}

impl TuiUserConfig {
    pub(in crate::app) fn scroll_settings(&self) -> ScrollSettings {
        ScrollSettings {
            acceleration_enabled: self
                .scroll_acceleration
                .and_then(|config| config.enabled)
                .unwrap_or(true),
            fixed_rows_per_tick: self
                .scroll_speed
                .filter(|speed| speed.is_finite() && *speed >= 0.001)
                .unwrap_or_else(|| ScrollSettings::default().fixed_rows_per_tick),
            smooth: self.smooth_scroll.unwrap_or(true),
        }
    }

    pub(in crate::app) fn timeline_settings(&self) -> TimelineSettings {
        TimelineSettings {
            message_folding: self
                .timeline
                .and_then(|config| config.message_folding)
                .unwrap_or(false),
            stream_animation: StreamAnimation::from_config(self.stream_animation.as_deref()),
        }
    }

    pub(in crate::app) fn enabled_palette_source_ids(&self) -> HashSet<String> {
        crate::config::TuiAppConfig::default()
            .enabled_palette_source_ids()
            .into_iter()
            .collect()
    }
}

/// Read `[tui.keymap]` (`"action/id" = ["ctrl+k", ...]` or a single string).
pub(in crate::app) fn keymap_from_config_value(
    value: &toml::Value,
) -> (crate::keymap::Keymap, Vec<String>) {
    let Some(table) = value
        .get("tui")
        .and_then(|tui| tui.get("keymap"))
        .and_then(|keymap| keymap.as_table())
    else {
        return (crate::keymap::Keymap::default(), Vec::new());
    };
    let entries = table.iter().map(|(action, keys)| {
        let keys = match keys {
            toml::Value::String(key) => vec![key.clone()],
            toml::Value::Array(keys) => keys
                .iter()
                .filter_map(|key| key.as_str().map(str::to_string))
                .collect(),
            _ => Vec::new(),
        };
        (action.as_str(), keys)
    });
    crate::keymap::Keymap::from_config(entries)
}

pub(in crate::app) fn load_tui_config() -> anyhow::Result<TuiUserConfig> {
    let path = tui_config_path();
    if !path.exists() {
        return Ok(TuiUserConfig::default());
    }
    let contents = std::fs::read_to_string(path)?;
    let value = match toml::from_str::<toml::Value>(&contents) {
        Ok(value) => value,
        Err(_) => {
            return Ok(TuiUserConfig {
                voice: fallback_voice_config_from_text(&contents),
                ..TuiUserConfig::default()
            });
        }
    };
    let (keymap, keymap_warnings) = keymap_from_config_value(&value);
    Ok(TuiUserConfig {
        keymap,
        keymap_warnings,
        spinner: value
            .get("tui")
            .and_then(|tui| tui.get("spinner"))
            .and_then(|spinner| spinner.as_str())
            .map(str::to_string),
        stream_animation: value
            .get("tui")
            .and_then(|tui| tui.get("stream_animation"))
            .and_then(|animation| animation.as_str())
            .map(str::to_string),
        scroll_acceleration: value
            .get("tui")
            .and_then(|tui| tui.get("scroll_acceleration"))
            .and_then(|config| config.as_table())
            .map(|config| TuiScrollAccelerationConfig {
                enabled: config.get("enabled").and_then(|enabled| enabled.as_bool()),
            }),
        smooth_scroll: value
            .get("tui")
            .and_then(|tui| tui.get("smooth_scroll"))
            .and_then(|smooth| smooth.as_bool()),
        scroll_speed: value
            .get("tui")
            .and_then(|tui| tui.get("scroll_speed"))
            .and_then(|speed| match speed {
                toml::Value::Float(value) if value.is_finite() => Some(*value as f32),
                toml::Value::Integer(value) => Some(*value as f32),
                _ => None,
            }),
        timeline: value
            .get("tui")
            .and_then(|tui| tui.get("timeline"))
            .and_then(|config| config.as_table())
            .map(|config| TuiTimelineConfig {
                message_folding: config
                    .get("message_folding")
                    .and_then(|enabled| enabled.as_bool()),
            }),
        voice: value
            .get("tui")
            .and_then(|tui| tui.get("voice"))
            .and_then(|config| config.as_table())
            .map(|config| VoiceConfig {
                enabled: config.get("enabled").and_then(|enabled| enabled.as_bool()),
                mode: config
                    .get("mode")
                    .and_then(|mode| mode.as_str())
                    .and_then(VoiceMode::from_config_value),
                record_command: config
                    .get("record_command")
                    .and_then(|command| command.as_str())
                    .map(str::to_string),
                provider: config
                    .get("provider")
                    .and_then(|provider| provider.as_str())
                    .map(str::to_string),
                model: config
                    .get("model")
                    .and_then(|model| model.as_str())
                    .map(str::to_string),
                language: config
                    .get("language")
                    .and_then(|language| language.as_str())
                    .map(str::to_string),
                mime_type: config
                    .get("mime_type")
                    .and_then(|mime_type| mime_type.as_str())
                    .map(str::to_string),
                hold_idle_stop_millis: config
                    .get("hold_idle_stop_millis")
                    .and_then(toml::Value::as_integer)
                    .and_then(|value| u64::try_from(value).ok()),
            }),
    })
}

pub(in crate::app) fn fallback_voice_config_from_text(contents: &str) -> Option<VoiceConfig> {
    let values = fallback_toml_table_assignments(contents, "tui.voice");
    if values.is_empty() {
        return None;
    }
    Some(VoiceConfig {
        enabled: values.get("enabled").and_then(|value| match value.trim() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }),
        mode: values
            .get("mode")
            .and_then(|value| fallback_toml_string(value))
            .and_then(VoiceMode::from_config_value),
        record_command: values
            .get("record_command")
            .and_then(|value| fallback_toml_string(value).map(str::to_string)),
        provider: values
            .get("provider")
            .and_then(|value| fallback_toml_string(value).map(str::to_string)),
        model: values
            .get("model")
            .and_then(|value| fallback_toml_string(value).map(str::to_string)),
        language: values
            .get("language")
            .and_then(|value| fallback_toml_string(value).map(str::to_string)),
        mime_type: values
            .get("mime_type")
            .and_then(|value| fallback_toml_string(value).map(str::to_string)),
        hold_idle_stop_millis: values
            .get("hold_idle_stop_millis")
            .and_then(|value| value.trim().parse::<u64>().ok()),
    })
}

pub(in crate::app) fn fallback_toml_table_assignments<'a>(
    contents: &'a str,
    table_name: &str,
) -> HashMap<&'a str, &'a str> {
    let header = format!("[{table_name}]");
    let mut in_table = false;
    let mut values = HashMap::new();
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_table = trimmed == header;
            continue;
        }
        if !in_table {
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if !key.is_empty() && !key.starts_with('#') {
            values.insert(key, value.trim());
        }
    }
    values
}

pub(in crate::app) fn fallback_toml_string(value: &str) -> Option<&str> {
    let value = value.trim();
    value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .or_else(|| {
            value
                .strip_prefix('\'')
                .and_then(|value| value.strip_suffix('\''))
        })
}

pub(in crate::app) fn save_tui_spinner(spinner: &str) -> anyhow::Result<()> {
    save_tui_value(&["spinner"], toml::Value::String(spinner.to_string()))
}

pub(in crate::app) fn save_tui_stream_animation(animation: &str) -> anyhow::Result<()> {
    save_tui_value(
        &["stream_animation"],
        toml::Value::String(animation.to_string()),
    )
}

pub(in crate::app) fn save_tui_message_folding(enabled: bool) -> anyhow::Result<()> {
    save_tui_value(
        &["timeline", "message_folding"],
        toml::Value::Boolean(enabled),
    )
}

pub(in crate::app) fn save_tui_value(
    path_segments: &[&str],
    saved_value: toml::Value,
) -> anyhow::Result<()> {
    let path = tui_config_path();
    let contents = if path.exists() {
        Some(std::fs::read_to_string(&path)?)
    } else {
        None
    };
    let mut value = if let Some(contents) = contents.as_deref() {
        match toml::from_str::<toml::Value>(contents)
            .and_then(|value| ensure_tui_config_table_shape(value, path_segments))
        {
            Ok(value) => value,
            Err(_err) => {
                let updated = patch_tui_config_text(contents, path_segments, saved_value)?;
                write_tui_config_file(&path, updated)?;
                return Ok(());
            }
        }
    } else {
        toml::Value::Table(toml::map::Map::new())
    };

    let root = value
        .as_table_mut()
        .ok_or_else(|| anyhow::anyhow!("config root must be a TOML table"))?;
    let tui = root
        .entry("tui".to_string())
        .or_insert_with(|| toml::Value::Table(toml::map::Map::new()));
    let tui = tui
        .as_table_mut()
        .ok_or_else(|| anyhow::anyhow!("[tui] config must be a TOML table"))?;
    insert_nested_toml_value(tui, path_segments, saved_value)?;

    write_tui_config_file(&path, toml::to_string_pretty(&value)?)?;
    Ok(())
}

pub(in crate::app) fn ensure_tui_config_table_shape(
    mut value: toml::Value,
    path_segments: &[&str],
) -> Result<toml::Value, toml::de::Error> {
    let Some(root) = value.as_table_mut() else {
        return toml::from_str("=");
    };
    if let Some(tui) = root.get_mut("tui")
        && !tui.is_table()
    {
        return toml::from_str("=");
    }
    let Some(tui) = root.get_mut("tui").and_then(toml::Value::as_table_mut) else {
        return Ok(value);
    };
    if nested_tui_path_conflicts(tui, path_segments) {
        return toml::from_str("=");
    }
    Ok(value)
}

pub(in crate::app) fn nested_tui_path_conflicts(
    table: &toml::map::Map<String, toml::Value>,
    path_segments: &[&str],
) -> bool {
    let Some((first, rest)) = path_segments.split_first() else {
        return true;
    };
    if rest.is_empty() {
        return false;
    }
    match table.get(*first) {
        Some(toml::Value::Table(child)) => nested_tui_path_conflicts(child, rest),
        Some(_) => true,
        None => false,
    }
}

pub(in crate::app) fn write_tui_config_file(path: &Path, contents: String) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, contents)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

pub(in crate::app) fn insert_nested_toml_value(
    table: &mut toml::map::Map<String, toml::Value>,
    path_segments: &[&str],
    value: toml::Value,
) -> anyhow::Result<()> {
    let Some((first, rest)) = path_segments.split_first() else {
        return Err(anyhow::anyhow!("config key path must not be empty"));
    };
    if rest.is_empty() {
        table.insert((*first).to_string(), value);
        return Ok(());
    }
    let child = table
        .entry((*first).to_string())
        .or_insert_with(|| toml::Value::Table(toml::map::Map::new()));
    let child = child
        .as_table_mut()
        .ok_or_else(|| anyhow::anyhow!("[tui.{first}] config must be a TOML table"))?;
    insert_nested_toml_value(child, rest, value)
}

pub(in crate::app) fn patch_tui_config_text(
    contents: &str,
    path_segments: &[&str],
    value: toml::Value,
) -> anyhow::Result<String> {
    let Some((key, table_segments)) = path_segments.split_last() else {
        anyhow::bail!("config key path must not be empty");
    };
    let table_name = std::iter::once("tui")
        .chain(table_segments.iter().copied())
        .collect::<Vec<_>>()
        .join(".");
    let literal = toml_value_literal(value)?;
    let assignment = format!("{key} = {literal}");

    let mut lines = contents.lines().map(str::to_string).collect::<Vec<_>>();
    let header = format!("[{table_name}]");
    let section_start = lines
        .iter()
        .position(|line| line.trim() == header)
        .map(|index| index + 1);

    if let Some(start) = section_start {
        let end = lines[start..]
            .iter()
            .position(|line| {
                let trimmed = line.trim();
                trimmed.starts_with('[') && trimmed.ends_with(']')
            })
            .map(|offset| start + offset)
            .unwrap_or(lines.len());
        if let Some(existing) = lines[start..end]
            .iter()
            .position(|line| toml_assignment_key(line).is_some_and(|existing| existing == *key))
            .map(|offset| start + offset)
        {
            lines[existing] = assignment;
        } else {
            lines.insert(end, assignment);
        }
    } else {
        if !lines.last().is_none_or(|line| line.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push(header);
        lines.push(assignment);
    }

    let mut updated = lines.join("\n");
    updated.push('\n');
    Ok(updated)
}

pub(in crate::app) fn toml_assignment_key(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') || trimmed.starts_with('[') {
        return None;
    }
    trimmed
        .split_once('=')
        .map(|(key, _)| key.trim())
        .filter(|key| !key.is_empty())
}

pub(in crate::app) fn toml_value_literal(value: toml::Value) -> anyhow::Result<String> {
    match value {
        toml::Value::Boolean(value) => Ok(value.to_string()),
        toml::Value::String(value) => Ok(format!("{value:?}")),
        toml::Value::Integer(value) => Ok(value.to_string()),
        toml::Value::Float(value) if value.is_finite() => Ok(value.to_string()),
        other => anyhow::bail!("unsupported fallback TOML value: {other:?}"),
    }
}

pub(in crate::app) fn tui_config_path() -> PathBuf {
    std::env::var_os("RODER_CONFIG_DIR")
        .or_else(|| std::env::var_os("RODER_DATA_DIR"))
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|home| home.join(".roder")))
        .unwrap_or_else(|| PathBuf::from(".roder"))
        .join("config.toml")
}
