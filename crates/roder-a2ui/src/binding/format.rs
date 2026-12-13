use super::{MAX_DEPTH, Resolver, text};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, Utc};
use serde_json::Value;
use std::fmt::Write;

pub(super) fn number(args: &Value, money: bool) -> Option<String> {
    let amount = super::number(&args["value"])?;
    let (unit, default_precision) = if money {
        let code = args["currency"].as_str()?;
        if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_alphabetic()) {
            return None;
        }
        match code.to_ascii_uppercase().as_str() {
            "USD" => ("$".to_owned(), 2),
            "EUR" => ("€".to_owned(), 2),
            "GBP" => ("£".to_owned(), 2),
            "JPY" => ("¥".to_owned(), 0),
            "KRW" => ("₩".to_owned(), 0),
            "INR" => ("₹".to_owned(), 2),
            "CNY" => ("CN¥".to_owned(), 2),
            "CAD" => ("CA$".to_owned(), 2),
            "AUD" => ("A$".to_owned(), 2),
            unit @ ("BHD" | "JOD" | "KWD" | "OMR" | "TND") => (format!("{unit} "), 3),
            other => (format!("{other} "), 2),
        }
    } else {
        (String::new(), 3)
    };
    let precision = match super::number(&args["decimals"]) {
        Some(n) if (0.0..=20.0).contains(&n) => n as usize,
        Some(_) => return None,
        None => default_precision,
    };
    let formatted = format!("{:.*}", precision, amount.abs());
    let (integer, decimals) = formatted.split_once('.').unwrap_or((&formatted, ""));
    let decimals = if !money && args["decimals"].is_null() {
        decimals.trim_end_matches('0')
    } else {
        decimals
    };
    let mut out = String::new();
    if amount.is_sign_negative() {
        out.push('-');
    }
    out.push_str(&unit);
    let group = args["grouping"] != false;
    for (index, digit) in integer.chars().enumerate() {
        if group && index > 0 && (integer.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    if !decimals.is_empty() {
        out.push('.');
        out.push_str(decimals);
    }
    Some(out)
}

fn datetime(value: &Value) -> Option<NaiveDateTime> {
    if let Some(ms) = value.as_i64() {
        return Some(
            DateTime::<Utc>::from_timestamp_millis(ms)?
                .with_timezone(&Local)
                .naive_local(),
        );
    }
    let iso = value.as_str()?;
    if let Ok(d) = DateTime::parse_from_rfc3339(iso) {
        return Some(d.with_timezone(&Local).naive_local());
    }
    if let Ok(day) = iso.parse::<NaiveDate>() {
        return day.and_hms_opt(0, 0, 0);
    }
    iso.parse()
        .ok()
        .or_else(|| NaiveDateTime::parse_from_str(iso, "%Y-%m-%dT%H:%M").ok())
}

pub(super) fn date(args: &Value) -> Option<String> {
    let date = datetime(&args["value"])?;
    let pattern = args["format"].as_str()?;
    if pattern.len() > 512 {
        return None;
    }
    let mut chars = pattern.chars().peekable();
    let mut literal = false;
    let mut out = String::new();
    while let Some(c) = chars.next() {
        if c == '\'' {
            if chars.next_if_eq(&'\'').is_some() {
                out.push(c);
            } else {
                literal = !literal;
            }
            continue;
        }
        if literal || !c.is_ascii_alphabetic() {
            out.push(c);
            continue;
        }
        let mut width = 1;
        while chars.next_if_eq(&c).is_some() {
            width += 1;
        }
        let fmt = match (c, width) {
            ('y', 2) => "%y",
            ('y', _) => "%Y",
            ('M', 1) => "%-m",
            ('M', 2) => "%m",
            ('M', 3) => "%b",
            ('M', _) => "%B",
            ('E', 1..=3) => "%a",
            ('E', _) => "%A",
            ('d', 1) => "%-d",
            ('d', _) => "%d",
            ('H', 1) => "%-H",
            ('H', _) => "%H",
            ('h', 1) => "%-I",
            ('h', _) => "%I",
            ('m', _) => "%M",
            ('s', _) => "%S",
            ('a', _) => "%p",
            _ => {
                out.extend(std::iter::repeat_n(c, width));
                continue;
            }
        };
        write!(&mut out, "{}", date.format(fmt)).ok()?;
    }
    Some(out)
}

impl Resolver<'_> {
    pub(super) fn interpolate(&mut self, mut rest: &str, depth: usize) -> Option<String> {
        let mut result = String::new();
        self.spend(rest.len())?;
        while let Some((prefix, mut tail)) = rest.split_once("${") {
            if let Some(escaped) = prefix.strip_suffix('\\') {
                result.push_str(escaped);
                result.push_str("${");
                rest = tail;
                continue;
            }
            result.push_str(prefix);
            let part = self.expression(&mut tail, depth)?;
            rest = tail.trim_start().strip_prefix('}')?;
            let fragment = text(&part);
            self.spend(fragment.len())?;
            result.push_str(&fragment);
        }
        result.push_str(rest);
        Some(result)
    }

    // Expressions inside formatString support literals, pointers and catalog
    // functions with named arguments. There is no evaluation of host code.
    fn expression(&mut self, source: &mut &str, depth: usize) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.spend(64)?;
        *source = source.trim_start();
        if source.starts_with(['\'', '"']) {
            return quoted(source).map(Value::String);
        }
        let end = source.find(['(', ')', '}', ','])?;
        let word = source[..end].trim_end();
        if word.is_empty() || word.contains(char::is_whitespace) {
            return None;
        }
        *source = &source[end..];
        if let Some(tail) = source.strip_prefix('(') {
            *source = tail.trim_start();
            let mut args = serde_json::Map::new();
            if !source.starts_with(')') {
                loop {
                    let (field, tail) = source.split_once(':')?;
                    if field.is_empty() || field.len() > 128 {
                        return None;
                    }
                    *source = tail;
                    let arg = self.expression(source, depth + 1)?;
                    args.insert(field.trim().into(), arg);
                    let Some(next) = source.trim_start().strip_prefix(',') else {
                        break;
                    };
                    *source = next.trim_start();
                }
            }
            *source = source.trim_start().strip_prefix(')')?;
            return self.call(word, &Value::Object(args), depth + 1, false);
        }
        match word {
            "@index" => self.call(word, &Value::Null, depth, false),
            "true" | "false" | "null" => serde_json::from_str(word).ok(),
            _ => match word.parse::<serde_json::Number>() {
                Ok(n) => Some(Value::Number(n)),
                Err(_) => self.read(word, depth + 1),
            },
        }
    }
}

pub(super) fn quoted(source: &mut &str) -> Option<String> {
    let mut chars = source.chars();
    let quote = chars.next()?;
    let mut value = String::new();
    while let Some(c) = chars.next() {
        if c == quote {
            *source = chars.as_str();
            return Some(value);
        }
        value.push(if c == '\\' { chars.next()? } else { c });
    }
    None
}
