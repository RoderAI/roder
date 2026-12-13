//! A2UI 1.0 operations and CopilotKit v2 envelopes. Decode the complete
//! payload before handing any changes to the surface store.

use std::collections::HashSet;

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;

#[cfg(test)]
mod tests;

pub(crate) const STANDARD_CATALOG: &str = "copilotkit/standard@1";
pub(crate) const BASIC_CATALOG: &str =
    "https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json";

#[derive(Debug)]
pub(crate) enum Operation {
    Create {
        id: String,
        catalog: String,
        send_data_model: bool,
    },
    Components {
        id: String,
        components: Vec<Value>,
    },
    Data {
        id: String,
        path: String,
        value: Option<Value>,
    },
    Delete {
        id: String,
    },
}

pub(crate) fn decode(input: &Value) -> Result<Vec<Operation>> {
    // Limit work even for callers supplying a Value without using serde_json's
    // parser. Encoded tool arguments spend from the same budget as the wrapper.
    let mut budget = 2 * 1024 * 1024;
    measure(input, 0, &mut budget)?;
    let mut out = Vec::new();
    envelope(input, &mut out, 0, &mut budget)?;
    Ok(out)
}

fn measure(value: &Value, depth: usize, budget: &mut usize) -> Result<()> {
    ensure!(depth <= 48, "A2UI nesting limit exceeded");
    let charge = 32
        + match value {
            Value::String(s) => s.len(),
            Value::Object(map) => map.keys().map(String::len).sum(),
            _ => 0,
        };
    *budget = budget
        .checked_sub(charge)
        .context("A2UI payload too large")?;
    match value {
        Value::Object(map) => {
            for child in map.values() {
                measure(child, depth + 1, budget)?;
            }
        }
        Value::Array(items) => {
            for child in items {
                measure(child, depth + 1, budget)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn envelope(
    input: &Value,
    out: &mut Vec<Operation>,
    depth: usize,
    budget: &mut usize,
) -> Result<()> {
    ensure!(depth < 5, "too many nested A2UI envelopes");
    if let Some(text) = input.as_str() {
        // Tool results and function arguments can be serialized JSON.
        let inner = serde_json::from_str(text).context("invalid A2UI tool JSON")?;
        measure(&inner, 0, budget)?;
        return envelope(&inner, out, depth + 1, budget);
    }
    if input.get("version").is_some() {
        return operation(input, out);
    }
    ensure!(
        input.get("a2uiSourceVersion").is_none_or(is_v1),
        "only A2UI 1.0 is supported"
    );
    if let Some(activity) = input.get("activityType") {
        ensure!(
            matches!(
                activity.as_str(),
                Some("a2ui-surface" | "generative-ui-surface")
            ),
            "expected A2UI surface activity"
        );
        return match input.get("type").and_then(Value::as_str) {
            Some("ACTIVITY_DELTA") => delta(&input["patch"], out),
            None | Some("ACTIVITY_SNAPSHOT") => envelope(&input["content"], out, depth + 1, budget),
            _ => bail!("unsupported A2UI activity type"),
        };
    }
    if input["type"] == "TOOL_CALL_RESULT" || input["role"] == "tool" {
        return envelope(&input["content"], out, depth + 1, budget);
    }
    if input["type"] == "function" {
        return envelope(&input["function"], out, depth + 1, budget);
    }
    if input.get("arguments").is_some() {
        ensure!(input["name"] == "render_ui", "expected render_ui tool call");
        return envelope(&input["arguments"], out, depth + 1, budget);
    }

    let mut wrappers = ["messages", "operations", "a2ui_operations"]
        .into_iter()
        .filter_map(|key| input.get(key));
    let batch = wrappers.next().unwrap_or(input);
    ensure!(wrappers.next().is_none(), "ambiguous A2UI envelope");
    let ops = batch
        .as_array()
        .context("expected A2UI 1.0 operation or batch")?;
    ensure!(
        !ops.is_empty() && ops.len() <= 1024,
        "invalid A2UI batch length"
    );
    for (index, item) in ops.iter().enumerate() {
        operation(item, out).with_context(|| format!("A2UI operation {index}"))?;
    }
    Ok(())
}

/// CopilotKit appends committed operations and updates activity metadata.
/// Replacement patches require the original snapshot to reconstruct state.
fn delta(patch: &Value, out: &mut Vec<Operation>) -> Result<()> {
    let items = patch.as_array().context("missing activity patch")?;
    ensure!(items.len() <= 1024, "A2UI activity patch too long");
    for item in items {
        match (item["op"].as_str(), item["path"].as_str()) {
            (Some("add"), Some("/operations/-" | "/a2ui_operations/-")) => {
                operation(&item["value"], out)?;
            }
            (Some("replace" | "add"), Some("/status" | "/rejected")) => {}
            _ => bail!("A2UI activity patch requires a complete snapshot"),
        }
    }
    Ok(())
}

fn identifier<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value[key]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 512)
        .with_context(|| format!("invalid or missing A2UI {key}"))
}

fn is_v1(version: &Value) -> bool {
    matches!(version.as_str(), Some("1.0" | "v1.0"))
}

fn operation(input: &Value, out: &mut Vec<Operation>) -> Result<()> {
    ensure!(is_v1(&input["version"]), "expected A2UI version 1.0");
    let map = input
        .as_object()
        .context("A2UI operation must be an object")?;
    ensure!(map.len() == 2, "expected a single A2UI operation");
    let (kind, payload) = map
        .iter()
        .find(|(key, _)| *key != "version")
        .context("missing A2UI operation")?;
    let surface_id = |allowed: &[&str]| {
        for key in payload
            .as_object()
            .context("invalid A2UI operation payload")?
            .keys()
        {
            ensure!(
                key == "surfaceId" || allowed.contains(&key.as_str()),
                "unexpected {kind} property"
            );
        }
        identifier(payload, "surfaceId")
    };
    match kind.as_str() {
        "createSurface" => {
            let id = surface_id(&[
                "catalogId",
                "sendDataModel",
                "metadata",
                "components",
                "dataModel",
            ])?;
            let catalog = match payload.get("catalogId") {
                None => STANDARD_CATALOG,
                Some(_) => identifier(payload, "catalogId")?,
            };
            ensure!(
                matches!(catalog, BASIC_CATALOG | STANDARD_CATALOG),
                "unsupported A2UI catalog"
            );
            let send_data_model = match payload.get("sendDataModel") {
                Some(v) => v.as_bool().context("sendDataModel must be a boolean")?,
                None => false,
            };
            out.push(Operation::Create {
                id: id.into(),
                catalog: catalog.into(),
                send_data_model,
            });
            if let Some(items) = payload.get("components") {
                out.push(components(id, items)?);
            }
            if let Some(data) = payload.get("dataModel") {
                out.push(data_update(id, "/", data)?);
            }
        }
        "updateComponents" => out.push(components(
            surface_id(&["components"])?,
            &payload["components"],
        )?),
        "updateDataModel" => {
            let id = surface_id(&["path", "value"])?;
            let path = match payload.get("path") {
                None => "/",
                Some(v) => v
                    .as_str()
                    .context("updateDataModel.path must be a string")?,
            };
            let value = payload
                .get("value")
                .context("updateDataModel.value is required")?;
            out.push(data_update(id, path, value)?);
        }
        "deleteSurface" => out.push(Operation::Delete {
            id: surface_id(&[])?.into(),
        }),
        _ => bail!("unsupported A2UI operation"),
    }
    Ok(())
}

fn components(id: &str, items: &Value) -> Result<Operation> {
    let nodes = items
        .as_array()
        .filter(|a| !a.is_empty())
        .context("expected non-empty components")?;
    let mut seen = HashSet::new();
    for node in nodes {
        let key = identifier(node, "id")?;
        ensure!(seen.insert(key), "duplicate component id {key}");
        ensure!(
            identifier(node, "component")? != "Surface",
            "Surface is reserved"
        );
        for handler in ["action", "onClick", "onSubmit"]
            .into_iter()
            .filter_map(|k| node.get(k))
        {
            let fields = handler.as_object().context("expected action object")?;
            ensure!(fields.len() == 1, "expected a single action");
            if let Some(event) = handler.get("event") {
                identifier(event, "name")?;
                ensure!(
                    event.get("context").is_none_or(Value::is_object),
                    "expected an action context object"
                );
            } else {
                identifier(&handler["functionCall"], "@call")?;
            }
        }
        for field in ["catalogId", "@catalogId"] {
            if node.get(field).is_some() {
                ensure!(
                    matches!(identifier(node, field)?, BASIC_CATALOG | STANDARD_CATALOG),
                    "unsupported component catalog"
                );
            }
        }
        if let Some(template) = node.get("children").filter(|children| children.is_object()) {
            identifier(template, "componentId")?;
            check_path(identifier(template, "path")?)?;
        }
        for (name, prop) in node.as_object().context("invalid A2UI component")? {
            if !matches!(name.as_str(), "metadata" | "@metadata") {
                binding(prop)?;
            }
        }
    }
    Ok(Operation::Components {
        id: id.into(),
        components: nodes.clone(),
    })
}

// Only component props are executable bindings. Data updates remain literal,
// even when their values happen to contain keys used by the protocol.
fn binding(value: &Value) -> Result<()> {
    match value {
        Value::Object(map) => {
            ensure!(
                map.len() != 1 || !map.contains_key("path"),
                "use @path in A2UI 1.0"
            );
            ensure!(
                !map.contains_key("call")
                    || !map
                        .keys()
                        .all(|k| matches!(k.as_str(), "call" | "args" | "returnType")),
                "use @call in A2UI 1.0"
            );
            if let Some(path) = map.get("@path") {
                ensure!(map.len() == 1, "unexpected binding fields");
                check_path(path.as_str().context("@path must be a string")?)?;
            } else if map.contains_key("@call") {
                identifier(value, "@call")?;
                ensure!(
                    map.keys()
                        .all(|k| matches!(k.as_str(), "@call" | "args" | "catalogId")),
                    "unexpected function fields"
                );
                if map.contains_key("catalogId") {
                    ensure!(
                        matches!(
                            identifier(value, "catalogId")?,
                            BASIC_CATALOG | STANDARD_CATALOG
                        ),
                        "unsupported function catalog"
                    );
                }
                ensure!(
                    map.get("args").is_none_or(Value::is_object),
                    "function args must be an object"
                );
            }
            for item in map.values() {
                binding(item)?;
            }
        }
        Value::Array(array) => {
            for item in array {
                binding(item)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn data_update(id: &str, path: &str, value: &Value) -> Result<Operation> {
    ensure!(path.starts_with('/'), "expected an absolute JSON pointer");
    check_path(path)?;
    ensure!(
        path != "/" || value.is_object(),
        "A2UI root data must be an object"
    );
    Ok(Operation::Data {
        id: id.into(),
        path: path.into(),
        value: (!value.is_null()).then(|| value.clone()),
    })
}

fn check_path(path: &str) -> Result<()> {
    ensure!(path.len() <= 4096, "A2UI pointer too long");
    if matches!(path, "/" | "") {
        return Ok(());
    }
    for (depth, segment) in path
        .strip_prefix('/')
        .unwrap_or(path)
        .split('/')
        .enumerate()
    {
        ensure!(
            depth < 64
                && !segment.is_empty()
                && !matches!(segment, "constructor" | "prototype" | "__proto__"),
            "invalid A2UI pointer segment"
        );
        let mut bytes = segment.bytes();
        while let Some(c) = bytes.next() {
            ensure!(
                c != b'~' || matches!(bytes.next(), Some(b'0' | b'1')),
                "bad A2UI pointer escape"
            );
        }
    }
    Ok(())
}
