use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use roder_api::inference::{ModelDescriptor, ReasoningEffortDescriptor};
use serde::Deserialize;

use super::{
    base_model_id, fallback_models, finalize_cursor_models, is_retired_model,
    reasoning_effort_sort_key,
};

const AVAILABLE_MODELS_PATH: &str = "/aiserver.v1.AiService/AvailableModels";

#[derive(Debug, Deserialize)]
struct AvailableModelsResponse {
    #[serde(default)]
    models: Vec<AvailableModel>,
}

#[derive(Debug, Deserialize)]
pub(super) struct AvailableModel {
    #[serde(default, rename = "serverModelName")]
    pub(super) server_model_name: Option<String>,
    #[serde(default)]
    pub(super) name: Option<String>,
    #[serde(default, rename = "clientDisplayName")]
    pub(super) client_display_name: Option<String>,
    #[serde(default, rename = "supportsAgent")]
    pub(super) supports_agent: bool,
    #[serde(default, rename = "tooltipData")]
    pub(super) tooltip_data: Option<TooltipData>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TooltipData {
    #[serde(default, rename = "markdownContent")]
    pub(super) markdown_content: String,
}

/// Fetch the agent-capable model set from Cursor's picker RPC and merge it into
/// the curated catalog. Errors (auth/network/HTTP) propagate so the caller can
/// fall back to the static catalog.
pub async fn discover_models(
    backend_base_url: String,
    access_token: String,
    client_version: String,
) -> anyhow::Result<Vec<ModelDescriptor>> {
    let url = format!(
        "{}{}",
        backend_base_url.trim_end_matches('/'),
        AVAILABLE_MODELS_PATH
    );
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()?;
    let response = client
        .post(url)
        .bearer_auth(&access_token)
        .header("connect-protocol-version", "1")
        .header("content-type", "application/json")
        .header("x-cursor-client-type", "cli")
        .header("x-cursor-client-version", client_version)
        .header("x-ghost-mode", "true")
        .body("{}")
        .send()
        .await?;
    let status = response.status();
    if !status.is_success() {
        anyhow::bail!("Cursor AvailableModels failed with HTTP {status}");
    }
    let payload: AvailableModelsResponse = response.json().await?;
    Ok(merge_live_into_catalog(payload.models))
}

/// Merge agent-capable picker models into the curated catalog: curated entries
/// are preserved verbatim (curated ids + rich metadata), then any new base id
/// not already present is appended with derived metadata.
pub(super) fn merge_live_into_catalog(live: Vec<AvailableModel>) -> Vec<ModelDescriptor> {
    let mut models = fallback_models();
    let mut known: std::collections::HashSet<String> =
        models.iter().map(|model| model.id.clone()).collect();
    let inferred_reasoning = inferred_reasoning_from_live_variants(&live);

    // Aggregate live variants by base id, keeping the largest context window
    // seen and a cleaned display name.
    let mut discovered: BTreeMap<String, (String, Option<u32>)> = BTreeMap::new();
    for model in live {
        if !model.supports_agent {
            continue;
        }
        let Some(raw_id) = model
            .server_model_name
            .clone()
            .or_else(|| model.name.clone())
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        let base = base_model_id(&raw_id);
        if !is_appendable_base_id(&base) {
            continue;
        }
        let display = clean_display_name(
            model
                .client_display_name
                .as_deref()
                .unwrap_or(base.as_str()),
        );
        let context_window = model
            .tooltip_data
            .as_ref()
            .and_then(|tooltip| context_window_from_text(&tooltip.markdown_content));
        let entry = discovered
            .entry(base)
            .or_insert_with(|| (display.clone(), context_window));
        if context_window.unwrap_or(0) > entry.1.unwrap_or(0) {
            entry.1 = context_window;
        }
    }

    for (id, (name, context_window)) in discovered {
        if known.contains(&id) {
            continue;
        }
        known.insert(id.clone());
        let mut descriptor = ModelDescriptor {
            id,
            name,
            context_window,
            default_reasoning: None,
            supported_reasoning: Vec::new(),
        };
        apply_inferred_reasoning(&mut descriptor, &inferred_reasoning);
        models.push(descriptor);
    }
    for model in &mut models {
        if model.supported_reasoning.is_empty() {
            apply_inferred_reasoning(model, &inferred_reasoning);
        }
    }
    finalize_cursor_models(models)
}

fn inferred_reasoning_from_live_variants(
    live: &[AvailableModel],
) -> BTreeMap<String, BTreeSet<String>> {
    let mut inferred: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for model in live {
        if !model.supports_agent {
            continue;
        }
        let Some(raw_id) = model
            .server_model_name
            .as_deref()
            .or(model.name.as_deref())
            .map(str::trim)
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        let base = base_model_id(raw_id);
        if !is_appendable_base_id(&base) {
            continue;
        }
        if let Some(effort) = picker_effort_token(raw_id) {
            inferred.entry(base).or_default().insert(effort);
        }
    }
    inferred
}

fn apply_inferred_reasoning(
    model: &mut ModelDescriptor,
    inferred: &BTreeMap<String, BTreeSet<String>>,
) {
    if !model.supported_reasoning.is_empty() {
        return;
    }
    let Some(efforts) = inferred.get(&model.id) else {
        return;
    };
    let mut options = efforts
        .iter()
        .map(|effort| ReasoningEffortDescriptor {
            effort: effort.clone(),
            description: format!("{effort} reasoning"),
        })
        .collect::<Vec<_>>();
    options.sort_by_key(|option| reasoning_effort_sort_key(&option.effort));
    if options.is_empty() {
        return;
    }
    model.supported_reasoning = options;
    if model.default_reasoning.is_none() {
        model.default_reasoning = model
            .supported_reasoning
            .iter()
            .map(|option| option.effort.clone())
            .max_by_key(|effort| reasoning_effort_sort_key(effort));
    }
}

/// Extract a normalized reasoning-effort token from a Cursor picker variant id
/// (e.g. `gpt-5.5-extra-high` -> `xhigh`).
pub(super) fn picker_effort_token(raw_id: &str) -> Option<String> {
    let mut s = raw_id.trim();
    loop {
        if let Some(rest) = s.strip_suffix("-fast") {
            s = rest;
            continue;
        }
        if let Some(rest) = s.strip_suffix("-thinking") {
            s = rest;
            continue;
        }
        for (suffix, effort) in [
            ("-extra-high", "xhigh"),
            ("-xhigh", "xhigh"),
            ("-medium", "medium"),
            ("-high", "high"),
            ("-low", "low"),
            ("-none", "none"),
            ("-max", "max"),
        ] {
            if s.ends_with(suffix) {
                return Some(effort.to_string());
            }
        }
        break;
    }
    None
}

/// Conservatively decide whether a discovered base id should be surfaced. We
/// skip meta ids (`auto`/`default`), namespaced/provider-prefixed ids, and
/// anything that does not look like a normal model slug, since those are not
/// known to work on the Run path.
pub(super) fn is_appendable_base_id(base: &str) -> bool {
    if base.is_empty() || base.contains('/') || is_retired_model(base) {
        return false;
    }
    if matches!(base, "auto" | "default") {
        return false;
    }
    base.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
}

/// Strip trailing effort/mode words Cursor adds to display names so the base
/// model reads cleanly (e.g. "Opus 4.8 Extra High Fast" -> "Opus 4.8").
pub(super) fn clean_display_name(name: &str) -> String {
    let drop = [
        "Fast", "Thinking", "Max", "High", "Extra", "Medium", "Low", "None",
    ];
    let mut words: Vec<&str> = name.split_whitespace().collect();
    while let Some(last) = words.last() {
        if drop.contains(last) {
            words.pop();
        } else {
            break;
        }
    }
    let cleaned = words.join(" ");
    if cleaned.is_empty() {
        name.trim().to_string()
    } else {
        cleaned
    }
}

/// Parse a context window like `200k` / `1M` from Cursor's tooltip markdown
/// (e.g. "...<br />200k context window<br />..."). Returns the token count.
pub(super) fn context_window_from_text(text: &str) -> Option<u32> {
    let pos = text.find("context window")?;
    // Walk back from "context window" over an optional space, a `k`/`m` unit,
    // and the contiguous digits before it.
    let prefix = text[..pos].trim_end();
    let (unit_idx, mult) = prefix.char_indices().rev().find_map(|(idx, c)| match c {
        'k' | 'K' => Some((idx, 1_000u64)),
        'm' | 'M' => Some((idx, 1_000_000u64)),
        _ => None,
    })?;
    let digits: String = prefix[..unit_idx]
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    let n: u64 = digits.parse().ok()?;
    Some(n.saturating_mul(mult).min(u64::from(u32::MAX)) as u32)
}
