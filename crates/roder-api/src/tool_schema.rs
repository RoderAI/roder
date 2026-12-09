use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Bidirectional canonical <-> provider-sanitized tool name mapping.
///
/// Shared across Chat Completions, Responses, Anthropic, and Gemini providers
/// so tool names containing provider-disallowed characters (such as `.` or `:`)
/// round-trip cleanly without collisions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolNameMapper {
    canonical_to_api: HashMap<String, String>,
    api_to_canonical: HashMap<String, String>,
    used_api_names: HashSet<String>,
}

impl ToolNameMapper {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.canonical_to_api.is_empty()
    }

    pub fn len(&self) -> usize {
        self.canonical_to_api.len()
    }

    /// Explicitly register a canonical <-> provider wire tool name pair.
    pub fn register(&mut self, canonical_name: &str, api_name: &str) {
        self.canonical_to_api
            .insert(canonical_name.to_string(), api_name.to_string());
        self.api_to_canonical
            .insert(api_name.to_string(), canonical_name.to_string());
        self.used_api_names.insert(api_name.to_string());
    }

    /// Sanitize `canonical_name` to ASCII `[A-Za-z0-9_-]`, resolve any
    /// collision with a numeric suffix (`_2`, `_3`, ...), register the pair,
    /// and return the resulting provider wire name.
    pub fn sanitize_and_register(&mut self, canonical_name: &str) -> String {
        self.sanitize_with_and_register(canonical_name, sanitize_tool_name)
    }

    /// Like [`Self::sanitize_and_register`], using a custom provider-specific
    /// sanitization function before collision deduplication and registration.
    pub fn sanitize_with_and_register(
        &mut self,
        canonical_name: &str,
        sanitize: impl FnOnce(&str) -> String,
    ) -> String {
        if let Some(existing) = self.canonical_to_api.get(canonical_name) {
            return existing.clone();
        }
        let base = sanitize(canonical_name);
        let base = if base.is_empty() {
            "tool".to_string()
        } else {
            base
        };
        let api_name = if !self.used_api_names.contains(&base) {
            base
        } else {
            let mut suffix = 2u32;
            loop {
                let candidate = format!("{base}_{suffix}");
                if !self.used_api_names.contains(&candidate) {
                    break candidate;
                }
                suffix += 1;
            }
        };
        self.register(canonical_name, &api_name);
        api_name
    }

    /// Look up the provider wire name for a canonical tool name, falling back
    /// to `canonical_name` itself if not registered.
    pub fn api_name<'a>(&'a self, canonical_name: &'a str) -> &'a str {
        self.canonical_to_api
            .get(canonical_name)
            .map_or(canonical_name, String::as_str)
    }

    /// Look up the canonical tool name for a provider wire name, falling back
    /// to `api_name` itself if not registered.
    pub fn canonical_name<'a>(&'a self, api_name: &'a str) -> &'a str {
        self.api_to_canonical
            .get(api_name)
            .map_or(api_name, String::as_str)
    }
}

/// Default provider-safe tool name sanitization replacing any character outside
/// `[A-Za-z0-9_-]` with `_`.
pub fn sanitize_tool_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolSchemaMode {
    Strict,
    Warning,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ToolSchemaPolicy {
    pub mode: ToolSchemaMode,
}

impl ToolSchemaPolicy {
    pub fn strict() -> Self {
        Self {
            mode: ToolSchemaMode::Strict,
        }
    }

    pub fn warning() -> Self {
        Self {
            mode: ToolSchemaMode::Warning,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolSchemaLintKind {
    NestedRequiredArray,
    MissingAdditionalProperties,
    AmbiguousFieldName,
    MismatchedDefault,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ToolSchemaLint {
    pub tool_name: String,
    pub pointer: String,
    pub kind: ToolSchemaLintKind,
    pub message: String,
    pub severity: ToolSchemaMode,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ToolSchemaReport {
    pub tool_name: String,
    pub schema: Value,
    #[serde(default)]
    pub lints: Vec<ToolSchemaLint>,
}

pub fn normalize_tool_schema(
    tool_name: &str,
    schema: &Value,
    policy: ToolSchemaPolicy,
) -> ToolSchemaReport {
    let schema = normalize_value(schema);
    let mut lints = Vec::new();
    lint_value(tool_name, "", &schema, policy, &mut lints);
    ToolSchemaReport {
        tool_name: tool_name.to_string(),
        schema,
        lints,
    }
}

fn normalize_value(value: &Value) -> Value {
    match value {
        Value::Object(object) => {
            let mut normalized = Map::new();
            push_key("type", object, &mut normalized);
            push_key("required", object, &mut normalized);
            if let Some(properties) = object.get("properties") {
                normalized.insert("properties".to_string(), normalize_properties(properties));
            }
            push_key("additionalProperties", object, &mut normalized);
            let mut rest = object
                .iter()
                .filter(|(key, _)| {
                    !matches!(
                        key.as_str(),
                        "type" | "required" | "properties" | "additionalProperties"
                    )
                })
                .collect::<Vec<_>>();
            rest.sort_by_key(|(key, _)| *key);
            for (key, value) in rest {
                normalized.insert(key.clone(), normalize_value(value));
            }
            Value::Object(normalized)
        }
        Value::Array(items) => Value::Array(items.iter().map(normalize_value).collect()),
        _ => value.clone(),
    }
}

fn normalize_properties(value: &Value) -> Value {
    let Value::Object(properties) = value else {
        return normalize_value(value);
    };
    let mut normalized = Map::new();
    let mut entries = properties.iter().collect::<Vec<_>>();
    entries.sort_by_key(|(key, _)| *key);
    for (key, value) in entries {
        normalized.insert(key.clone(), normalize_value(value));
    }
    Value::Object(normalized)
}

fn push_key(key: &str, source: &Map<String, Value>, target: &mut Map<String, Value>) {
    if let Some(value) = source.get(key) {
        target.insert(key.to_string(), normalize_value(value));
    }
}

fn lint_value(
    tool_name: &str,
    pointer: &str,
    value: &Value,
    policy: ToolSchemaPolicy,
    lints: &mut Vec<ToolSchemaLint>,
) {
    let Value::Object(object) = value else {
        return;
    };
    if object.get("type").and_then(Value::as_str) == Some("object")
        && object.get("additionalProperties").and_then(Value::as_bool) != Some(false)
    {
        push_lint(
            lints,
            tool_name,
            pointer,
            ToolSchemaLintKind::MissingAdditionalProperties,
            "object schema should set additionalProperties: false",
            policy,
        );
    }
    if !pointer.is_empty() && object.get("required").is_some_and(Value::is_array) {
        push_lint(
            lints,
            tool_name,
            pointer,
            ToolSchemaLintKind::NestedRequiredArray,
            "nested object schemas with required arrays are brittle for model tool calls",
            policy,
        );
    }
    if let Some(properties) = object.get("properties").and_then(Value::as_object) {
        for (name, property) in properties {
            if matches!(name.as_str(), "file" | "text" | "input" | "value") {
                push_lint(
                    lints,
                    tool_name,
                    &format!("{pointer}/properties/{name}"),
                    ToolSchemaLintKind::AmbiguousFieldName,
                    "prefer specific coding-agent argument names such as path, content, query, or command",
                    policy,
                );
            }
            if let Some(default) = property.get("default")
                && default.is_null()
            {
                push_lint(
                    lints,
                    tool_name,
                    &format!("{pointer}/properties/{name}/default"),
                    ToolSchemaLintKind::MismatchedDefault,
                    "null defaults are ambiguous unless the runtime applies the same default",
                    policy,
                );
            }
            lint_value(
                tool_name,
                &format!("{pointer}/properties/{name}"),
                property,
                policy,
                lints,
            );
        }
    }
}

fn push_lint(
    lints: &mut Vec<ToolSchemaLint>,
    tool_name: &str,
    pointer: &str,
    kind: ToolSchemaLintKind,
    message: &str,
    policy: ToolSchemaPolicy,
) {
    lints.push(ToolSchemaLint {
        tool_name: tool_name.to_string(),
        pointer: if pointer.is_empty() {
            "/".to_string()
        } else {
            pointer.to_string()
        },
        kind,
        message: message.to_string(),
        severity: policy.mode,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitized_names_replace_dots() {
        assert_eq!(sanitize_tool_name("discovery.list"), "discovery_list");
        assert_eq!(sanitize_tool_name("apply_patch"), "apply_patch");
    }

    #[test]
    fn tool_schema_normalizes_required_before_properties_at_every_object_layer() {
        let schema = serde_json::json!({
            "additionalProperties": false,
            "properties": {
                "edits": {
                    "properties": {
                        "new_string": { "type": "string" },
                        "old_string": { "type": "string" }
                    },
                    "additionalProperties": false,
                    "required": ["old_string", "new_string"],
                    "type": "object"
                },
                "path": { "type": "string" }
            },
            "required": ["path", "edits"],
            "type": "object"
        });

        let report = normalize_tool_schema("multi_edit", &schema, ToolSchemaPolicy::strict());
        let json = serde_json::to_string(&report.schema).unwrap();
        let root_required = json.find(r#""required""#).unwrap();
        let root_properties = json.find(r#""properties""#).unwrap();
        let nested = json.find(r#""edits":{"#).unwrap();
        let nested_required = json[nested..].find(r#""required""#).unwrap() + nested;
        let nested_properties = json[nested..].find(r#""properties""#).unwrap() + nested;

        assert!(root_required < root_properties, "{json}");
        assert!(nested_required < nested_properties, "{json}");
    }

    #[test]
    fn tool_schema_lints_include_tool_name_and_json_pointer() {
        let schema = serde_json::json!({
            "type": "object",
            "properties": {
                "input": {
                    "type": "object",
                    "required": ["value"],
                    "properties": {
                        "value": { "type": "string", "default": null }
                    }
                }
            }
        });

        let report = normalize_tool_schema("bad_tool", &schema, ToolSchemaPolicy::strict());

        assert!(report.lints.iter().any(|lint| lint.tool_name == "bad_tool"
            && lint.pointer == "/"
            && lint.kind == ToolSchemaLintKind::MissingAdditionalProperties));
        assert!(
            report
                .lints
                .iter()
                .any(|lint| lint.pointer == "/properties/input"
                    && lint.kind == ToolSchemaLintKind::NestedRequiredArray)
        );
    }

    #[test]
    fn tool_name_mapper_sanitizes_deduplicates_and_round_trips() {
        let mut mapper = ToolNameMapper::new();
        let first = mapper.sanitize_and_register("mcp.server.read");
        let second = mapper.sanitize_and_register("mcp:server:read");
        let again = mapper.sanitize_and_register("mcp.server.read");

        assert_eq!(first, "mcp_server_read");
        assert_eq!(second, "mcp_server_read_2");
        assert_eq!(again, "mcp_server_read");
        assert_eq!(mapper.api_name("mcp.server.read"), "mcp_server_read");
        assert_eq!(mapper.api_name("mcp:server:read"), "mcp_server_read_2");
        assert_eq!(mapper.canonical_name("mcp_server_read"), "mcp.server.read");
        assert_eq!(
            mapper.canonical_name("mcp_server_read_2"),
            "mcp:server:read"
        );
        assert_eq!(mapper.api_name("unregistered"), "unregistered");
        assert_eq!(mapper.canonical_name("unregistered"), "unregistered");
    }
}
