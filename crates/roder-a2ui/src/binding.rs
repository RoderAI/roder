//! Side-effect-free A2UI value bindings. Data read through a pointer is literal,
//! even if the user entered something that looks like another binding.
mod calc;
mod format;

use regex::{Regex, RegexBuilder};
use serde_json::{Value, json};
use std::sync::LazyLock;

pub(crate) fn pointer(scope: &str, path: &str) -> String {
    let scope = if scope == "/" { "" } else { scope };
    match path {
        "" => scope.to_owned(),
        "/" => String::new(),
        p if p.starts_with('/') => p.to_owned(),
        p => format!("{scope}/{p}"),
    }
}

pub(crate) fn resolve(value: &Value, data: &Value, scope: &str) -> Value {
    Resolver {
        data,
        scope,
        remaining: 1024 * 1024,
    }
    .walk(value, 0, true, false)
    .unwrap_or_default()
}

struct Resolver<'a> {
    data: &'a Value,
    scope: &'a str,
    // Bound nested templates, repeated references to large data and calls that
    // amplify their input. A single budget follows an entire resolution.
    remaining: usize,
}

const MAX_DEPTH: usize = 32;

impl Resolver<'_> {
    fn spend(&mut self, bytes: usize) -> Option<()> {
        self.remaining = self.remaining.checked_sub(bytes)?;
        Some(())
    }

    fn read(&mut self, path: &str, depth: usize) -> Option<Value> {
        let key = pointer(self.scope, path);
        let value = self.data.pointer(&key).unwrap_or(&Value::Null);
        self.walk(value, depth, false, false)
    }

    fn walk(&mut self, v: &Value, depth: usize, dynamic: bool, condition: bool) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.spend(32)?;
        match v {
            Value::Object(map) => {
                if dynamic {
                    if let Some(path) = v["@path"].as_str() {
                        return self.read(path, depth + 1);
                    }
                    if let Some(func) = v["@call"].as_str() {
                        let args = self.walk(&v["args"], depth + 1, true, false)?;
                        return Some(
                            self.call(func, &args, depth + 1, condition)
                                .unwrap_or_default(),
                        );
                    }
                }
                // Event arguments are read when activated, so they see the
                // latest edits even when an older render started the click.
                let component = depth == 0 && v["component"].is_string();
                let mut out = serde_json::Map::new();
                for (name, child) in map {
                    self.spend(name.len())?;
                    let event =
                        component && matches!(name.as_str(), "onClick" | "action" | "onSubmit");
                    let field =
                        self.walk(child, depth + 1, dynamic && !event, name == "condition")?;
                    out.insert(name.clone(), field);
                }
                Some(Value::Object(out))
            }
            Value::Array(items) => {
                let mut out = Vec::new();
                for child in items {
                    out.push(self.walk(child, depth + 1, dynamic, false)?);
                }
                Some(Value::Array(out))
            }
            _ => {
                self.spend(v.as_str().map_or(0, str::len))?;
                Some(v.clone())
            }
        }
    }

    fn call(&mut self, name: &str, args: &Value, depth: usize, condition: bool) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.spend(64)?;
        let value = &args["value"];
        match name {
            "@index" => {
                let index = self.scope.rsplit_once('/')?.1.parse::<i64>().ok()?;
                Some(
                    index
                        .checked_add(args["offset"].as_i64().unwrap_or(0))?
                        .into(),
                )
            }
            "and" => Some(args["values"].as_array()?.iter().all(truth).into()),
            "or" => Some(args["values"].as_array()?.iter().any(truth).into()),
            "not" => Some((!truth(value)).into()),
            "required" | "email" | "regex" | "length" | "numeric" => {
                let result = validate(name, args);
                if condition {
                    Some(result)
                } else {
                    Some(result["valid"].clone())
                }
            }
            "formatNumber" | "formatCurrency" => {
                format::number(args, name == "formatCurrency").map(Value::String)
            }
            "formatDate" => format::date(args).map(Value::String),
            "formatString" => self
                .interpolate(value.as_str()?, depth + 1)
                .map(Value::String),
            "pluralize" => {
                let category = match number(value)?.abs() {
                    0.0 => "zero",
                    1.0 => "one",
                    _ => "other",
                };
                let form = args[category].as_str().or_else(|| args["other"].as_str())?;
                self.spend(form.len())?;
                Some(form.into())
            }
            "calc" => calc::evaluate(args["expression"].as_str()?, args, None, self),
            "series" => self.series(args, depth),
            // Event-only calls such as openUrl and setData cannot run here.
            _ => None,
        }
    }
}

fn number(value: &Value) -> Option<f64> {
    let n = value
        .as_f64()
        .or_else(|| value.as_str()?.trim().parse().ok())?;
    n.is_finite().then_some(n)
}

fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Number(n) if n.is_f64() => n.to_string().trim_end_matches(".0").to_owned(),
        _ => value.to_string(),
    }
}

fn truth(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(v) => *v,
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_f64() != Some(0.0),
        _ => value["valid"].as_bool().unwrap_or(true),
    }
}

fn validate(name: &str, args: &Value) -> Value {
    static EMAIL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[^\s@]+@[^\s@]+\.[^\s@]+$").expect("valid email pattern"));
    let v = &args["value"];
    let fail = |code: &str, message: &str| json!({"valid":false,"message":message,"code":code});
    match name {
        "required" if v.is_null() || v == "" || v.as_array().is_some_and(Vec::is_empty) => {
            return fail("required", "Required");
        }
        "email" if !EMAIL.is_match(&text(v)) => {
            return fail("email", "Invalid email address");
        }
        "regex" => {
            let matches = args["pattern"]
                .as_str()
                .filter(|s| s.len() <= 1024)
                .is_some_and(|s| {
                    RegexBuilder::new(s)
                        .size_limit(256 * 1024)
                        .dfa_size_limit(256 * 1024)
                        .build()
                        .is_ok_and(|pattern| pattern.is_match(&text(v)))
                });
            if !matches {
                return fail("pattern", "Invalid format");
            }
        }
        "length" | "numeric" => {
            let length = name == "length";
            let actual = if length {
                text(v).encode_utf16().count() as f64
            } else if let Some(n) = number(v) {
                n
            } else {
                return fail("notANumber", "Must be a number");
            };
            let unit = if length { " characters" } else { "" };
            if let Some(min) = number(&args["min"])
                && actual < min
            {
                return fail(
                    if length { "tooShort" } else { "tooSmall" },
                    &format!("At least {min}{unit}"),
                );
            }
            if let Some(max) = number(&args["max"])
                && actual > max
            {
                return fail(
                    if length { "tooLong" } else { "tooLarge" },
                    &format!("At most {max}{unit}"),
                );
            }
        }
        _ => {}
    }
    json!({"valid":true})
}

#[derive(Debug, PartialEq)]
pub(crate) struct Notice {
    pub message: String,
    pub blocking: bool,
}

/// Give the first error priority over non-blocking warnings and hints.
pub(crate) fn validation(checks: &Value) -> Option<Notice> {
    let mut advice = None;
    for check in checks.as_array()? {
        let result = &check["condition"];
        if result.as_bool().or_else(|| result["valid"].as_bool()) == Some(true) {
            continue;
        }
        let severity = result["severity"]
            .as_str()
            .or_else(|| check["severity"].as_str());
        let blocking = !matches!(severity, Some("info" | "warning"));
        let message = check["message"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| result["message"].as_str())
            .unwrap_or(if blocking {
                "Invalid value"
            } else {
                "Check this value"
            });
        let notice = Notice {
            message: message.to_owned(),
            blocking,
        };
        if blocking {
            return Some(notice);
        }
        advice.get_or_insert(notice);
    }
    advice
}

#[cfg(test)]
mod tests;
