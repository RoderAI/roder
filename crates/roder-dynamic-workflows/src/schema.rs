//! Structured answers: asking for JSON, checking it, and inventing samples.

use anyhow::Context;
use jsonschema::Validator;
use serde_json::{Map, Value, json};

const MAX_SCHEMA_BYTES: usize = 256 * 1024;
const MAX_SAMPLE_DEPTH: usize = 16;

pub(crate) fn compile(schema: &Value) -> anyhow::Result<Validator> {
    anyhow::ensure!(
        schema.to_string().len() <= MAX_SCHEMA_BYTES,
        "schema is larger than {} KB",
        MAX_SCHEMA_BYTES / 1024
    );
    // Without default features there is no HTTP or file retriever, so a schema
    // cannot reach outside itself.
    jsonschema::options()
        .build(schema)
        .map_err(|error| anyhow::anyhow!("schema is not a valid JSON Schema: {error}"))
}

pub(crate) fn instructions(schema: &Value) -> String {
    format!(
        "Do the work first. Then end your final message with one ```json code block holding a \
         single JSON value that matches this JSON Schema, and nothing after it:\n{schema}"
    )
}

pub(crate) fn correction(problem: &str) -> String {
    format!(
        "Your last message could not be used: {problem}\nReply with only the corrected ```json \
         code block. Do not redo the work."
    )
}

/// The JSON in an agent's final message: the last fenced block, or else the
/// whole message.
pub(crate) fn parse(validator: &Validator, message: &str) -> anyhow::Result<Value> {
    let message = message.trim();
    let fenced = message.rfind("```json").and_then(|start| {
        let body = &message[start + "```json".len()..];
        // JSON strings may hold fences too, so the block ends at the last one.
        body.rfind("```").map(|end| &body[..end])
    });
    let value: Value = serde_json::from_str(fenced.unwrap_or(message).trim())
        .context("it does not end with a ```json block holding valid JSON")?;
    validator
        .validate(&value)
        .map_err(|error| anyhow::anyhow!("the JSON does not match the schema: {error}"))?;
    Ok(value)
}

/// A plausible value for a dry run.
pub(crate) fn sample(schema: &Value) -> Value {
    sample_at(schema, schema, 0)
}

fn sample_at(root: &Value, schema: &Value, depth: usize) -> Value {
    if depth > MAX_SAMPLE_DEPTH {
        return Value::Null;
    }
    if let Some(target) = schema["$ref"]
        .as_str()
        .and_then(|reference| root.pointer(reference.strip_prefix('#')?))
    {
        return sample_at(root, target, depth + 1);
    }
    for key in ["const", "default"] {
        if let Some(value) = schema.get(key) {
            return value.clone();
        }
    }
    for key in ["examples", "enum"] {
        if let Some(value) = schema[key].as_array().and_then(|values| values.first()) {
            return value.clone();
        }
    }
    for key in ["anyOf", "oneOf", "allOf"] {
        if let Some(choice) = schema[key].as_array().and_then(|choices| choices.first()) {
            return sample_at(root, choice, depth + 1);
        }
    }
    let kind = schema["type"]
        .as_str()
        .or_else(|| schema["type"].as_array()?.first()?.as_str());
    match kind {
        Some("string") => json!("sample"),
        Some("integer") => schema.get("minimum").cloned().unwrap_or(json!(1)),
        Some("number") => schema.get("minimum").cloned().unwrap_or(json!(0.5)),
        Some("boolean") => json!(true),
        Some("array") => {
            let most = schema["maxItems"].as_u64().unwrap_or(u64::MAX);
            let count = schema["minItems"].as_u64().unwrap_or(0).max(2).min(most);
            let item = sample_at(root, &schema["items"], depth + 1);
            Value::Array(vec![item; count.min(64) as usize])
        }
        Some("null") => Value::Null,
        _ => match schema["properties"].as_object() {
            Some(properties) => properties
                .iter()
                .map(|(key, schema)| (key.clone(), sample_at(root, schema, depth + 1)))
                .collect::<Map<_, _>>()
                .into(),
            None => json!({}),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> Value {
        json!({
            "type": "object",
            "required": ["ok", "notes"],
            "properties": {
                "ok": { "type": "boolean" },
                "severity": { "enum": ["high", "low"] },
                "notes": { "type": "array", "minItems": 1, "items": { "$ref": "#/$defs/note" } }
            },
            "$defs": { "note": { "type": "string" } }
        })
    }

    #[test]
    fn reads_the_last_block_and_checks_it() {
        let validator = compile(&schema()).unwrap();
        let answer =
            "Draft:\n```json\n{}\n```\nFinal:\n```json\n{\"ok\": true, \"notes\": [\"```\"]}\n```";
        assert_eq!(parse(&validator, answer).unwrap()["notes"][0], "```");
        assert!(parse(&validator, "{\"ok\": true, \"notes\": [\"a\"]}").is_ok());

        let wrong = parse(&validator, "```json\n{\"ok\": \"yes\"}\n```").unwrap_err();
        assert!(wrong.to_string().contains("does not match the schema"));
        assert!(parse(&validator, "All clear.").is_err());
    }

    #[test]
    fn samples_match_their_schema() {
        let schema = schema();
        let sample = sample(&schema);
        assert!(compile(&schema).unwrap().is_valid(&sample), "{sample}");
        assert_eq!(sample["severity"], "high");
    }

    #[test]
    fn schemas_cannot_load_other_files() {
        for reference in ["https://example.com/a.json", "file:///etc/hosts"] {
            assert!(
                compile(&json!({ "$ref": reference })).is_err(),
                "{reference}"
            );
        }
    }
}
