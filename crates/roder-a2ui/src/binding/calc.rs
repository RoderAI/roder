//! CopilotKit's calc and series value extensions. A bounded precedence parser
//! accepts arithmetic over scalar arguments only. There is no script engine.
use super::{MAX_DEPTH, Resolver, format::quoted, number, text, truth};
use regex::Regex;
use serde_json::Value;
use std::{f64::consts, sync::LazyLock};

type Index<'a> = Option<(&'a str, f64)>;

pub(super) fn evaluate(
    source: &str,
    args: &Value,
    index: Index<'_>,
    resolver: &mut Resolver<'_>,
) -> Option<Value> {
    if source.len() > 4096 {
        return None;
    }
    resolver.spend(source.len())?;
    let mut parser = Parser {
        source,
        args,
        index,
        resolver,
    };
    let result = parser.expr(0, 0, true)?;
    parser.source.trim().is_empty().then_some(result)
}

struct Parser<'s, 'r, 'd> {
    source: &'s str,
    args: &'s Value,
    index: Index<'s>,
    resolver: &'r mut Resolver<'d>,
}

const OPERATORS: &[(&str, u8)] = &[
    ("||", 1),
    ("&&", 2),
    ("==", 3),
    ("!=", 3),
    ("<=", 4),
    (">=", 4),
    ("<", 4),
    (">", 4),
    ("+", 5),
    ("-", 5),
    ("*", 6),
    ("/", 6),
    ("%", 6),
    ("^", 8),
];

fn scalar(n: f64) -> Option<Value> {
    if n.fract() == 0.0 && n.abs() <= (1u64 << 53) as f64 {
        Some((n as i64).into())
    } else {
        n.is_finite().then(|| n.into())
    }
}

fn numeric(value: &Value) -> Option<f64> {
    match value {
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => number(value),
    }
}

impl Parser<'_, '_, '_> {
    fn eat(&mut self, token: &str) -> bool {
        self.source = self.source.trim_start();
        if let Some(tail) = self.source.strip_prefix(token) {
            self.source = tail;
            true
        } else {
            false
        }
    }

    fn expr(&mut self, min: u8, depth: usize, live: bool) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.resolver.spend(24)?;
        let mut lhs = self.atom(depth + 1, live)?;
        loop {
            self.source = self.source.trim_start();
            let Some(&(op, precedence)) =
                OPERATORS.iter().find(|(op, _)| self.source.starts_with(op))
            else {
                break;
            };
            if precedence < min {
                break;
            }
            self.source = &self.source[op.len()..];
            // Consume skipped branches to check syntax without evaluating them.
            let short = (op == "&&" && !truth(&lhs)) || (op == "||" && truth(&lhs));
            let rhs = self.expr(precedence + u8::from(op != "^"), depth + 1, live && !short)?;
            if live {
                lhs = self.apply(op, lhs, rhs)?;
            }
        }
        if min == 0 && self.eat("?") {
            let yes = self.expr(0, depth + 1, live && truth(&lhs))?;
            self.eat(":").then_some(())?;
            let no = self.expr(0, depth + 1, live && !truth(&lhs))?;
            lhs = if truth(&lhs) { yes } else { no };
        }
        Some(lhs)
    }

    fn atom(&mut self, depth: usize, live: bool) -> Option<Value> {
        static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"^(?:[a-zA-Z_][a-zA-Z_0-9]*|(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][+-]?[0-9]+)?)",
            )
            .expect("valid scalar token")
        });
        if self.eat("(") {
            let value = self.expr(0, depth, live)?;
            return self.eat(")").then_some(value);
        }
        if self.eat("!") {
            return Some((!truth(&self.expr(7, depth, live)?)).into());
        }
        let negative = self.eat("-");
        if negative || self.eat("+") {
            let value = self.expr(7, depth, live)?;
            if !live {
                return Some(Value::Null);
            }
            return scalar(numeric(&value)? * if negative { -1.0 } else { 1.0 });
        }
        if self.source.starts_with(['\'', '"']) {
            return quoted(&mut self.source).map(Value::String);
        }
        let token = TOKEN.find(self.source)?.as_str();
        self.source = &self.source[token.len()..];
        if self.eat("(") {
            let mut values = Vec::new();
            if !self.eat(")") {
                loop {
                    let arg = self.expr(0, depth, live)?;
                    if live {
                        values.push(numeric(&arg)?);
                    }
                    if self.eat(")") {
                        break;
                    }
                    self.eat(",").then_some(())?;
                }
            }
            return if live {
                math(token, &values)
            } else {
                Some(Value::Null)
            };
        }
        if !live {
            return Some(Value::Null);
        }
        if let Some((key, n)) = self.index
            && key == token
        {
            return scalar(n);
        }
        if let Some(v) = self.args.get(token) {
            if v.is_array() || v.is_object() {
                return None;
            }
            self.resolver.spend(v.as_str().map_or(0, str::len))?;
            return Some(v.clone());
        }
        match token {
            "pi" => scalar(consts::PI),
            "e" => scalar(consts::E),
            "true" | "false" => Some((token == "true").into()),
            _ => scalar(token.parse().ok()?),
        }
    }

    fn apply(&mut self, op: &str, lhs: Value, rhs: Value) -> Option<Value> {
        match op {
            "||" => return Some((truth(&lhs) || truth(&rhs)).into()),
            "&&" => return Some((truth(&lhs) && truth(&rhs)).into()),
            "==" | "!=" => {
                let same = match (numeric(&lhs), numeric(&rhs)) {
                    (Some(a), Some(b)) if !lhs.is_string() || !rhs.is_string() => a == b,
                    _ => lhs == rhs,
                };
                return Some((same == (op == "==")).into());
            }
            "+" if lhs.is_string() || rhs.is_string() => {
                let (a, b) = (text(&lhs), text(&rhs));
                self.resolver.spend(a.len() + b.len())?;
                return Some((a + &b).into());
            }
            _ => {}
        }
        let (a, b) = (numeric(&lhs)?, numeric(&rhs)?);
        scalar(match op {
            "+" => a + b,
            "-" => a - b,
            "*" => a * b,
            "/" => a / b,
            "%" => a % b,
            "^" => a.powf(b),
            "<" => return Some((a < b).into()),
            ">" => return Some((a > b).into()),
            "<=" => return Some((a <= b).into()),
            ">=" => return Some((a >= b).into()),
            _ => return None,
        })
    }
}

fn math(name: &str, values: &[f64]) -> Option<Value> {
    scalar(match (name, values) {
        ("min", _) => values.iter().copied().reduce(f64::min)?,
        ("max", _) => values.iter().copied().reduce(f64::max)?,
        ("abs", [x]) => x.abs(),
        ("round", [x]) => x.round(),
        ("round", [x, d]) if d.abs() <= 20.0 => {
            let scale = 10f64.powf(*d);
            (x * scale).round() / scale
        }
        ("ceil", [x]) => x.ceil(),
        ("floor", [x]) => x.floor(),
        ("pow", [x, y]) => x.powf(*y),
        ("sqrt", [x]) => x.sqrt(),
        ("exp", [x]) => x.exp(),
        ("ln", [x]) => x.ln(),
        ("log10", [x]) => x.log10(),
        _ => return None,
    })
}

// A closing brace inside a string literal belongs to the expression.
// Skip literals with the parser's own quote and escape rules.
fn series_expression(source: &str) -> Option<(&str, &str)> {
    let mut tail = source;
    loop {
        tail = &tail[tail.find(['}', '\'', '"'])?..];
        if let Some(rest) = tail.strip_prefix('}') {
            return Some((&source[..source.len() - tail.len()], rest));
        }
        quoted(&mut tail)?;
    }
}

impl Resolver<'_> {
    pub(super) fn series(&mut self, args: &Value, depth: usize) -> Option<Value> {
        let count = number(&args["count"])?;
        if count.fract() != 0.0 || !(0.0..=1000.0).contains(&count) {
            return None;
        }
        let key = args["variable"].as_str().unwrap_or("i");
        if key.is_empty()
            || !key
                .bytes()
                .enumerate()
                .all(|(i, b)| b == b'_' || b.is_ascii_alphabetic() || i > 0 && b.is_ascii_digit())
        {
            return None;
        }
        let start = number(&args["start"]).unwrap_or(1.0);
        let item = args.get("item")?;
        let mut output = Vec::new();
        for i in 0..count as usize {
            output.push(self.fill(item, args, Some((key, start + i as f64)), depth + 1)?);
        }
        Some(Value::Array(output))
    }

    fn fill(
        &mut self,
        value: &Value,
        args: &Value,
        index: Index<'_>,
        depth: usize,
    ) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.spend(32)?;
        match value {
            Value::Array(items) => {
                let mut out = Vec::new();
                for item in items {
                    out.push(self.fill(item, args, index, depth + 1)?);
                }
                Some(Value::Array(out))
            }
            Value::Object(fields) => {
                let mut out = serde_json::Map::new();
                for (key, child) in fields {
                    self.spend(key.len())?;
                    out.insert(key.clone(), self.fill(child, args, index, depth + 1)?);
                }
                Some(Value::Object(out))
            }
            Value::String(template) => {
                self.spend(template.len())?;
                let mut remaining = template.as_str();
                let mut out = String::new();
                while let Some((prefix, tail)) = remaining.split_once("${") {
                    let (expr, rest) = series_expression(tail)?;
                    let part = evaluate(expr, args, index, self)?;
                    if prefix.is_empty() && out.is_empty() && rest.is_empty() {
                        return Some(part);
                    }
                    out.push_str(prefix);
                    out.push_str(&text(&part));
                    remaining = rest;
                }
                out.push_str(remaining);
                Some(out.into())
            }
            _ => Some(value.clone()),
        }
    }
}
