use serde_json::Value;
use std::collections::HashSet;

fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn js_slice(value: &str, max_utf16_units: usize) -> String {
    let units: Vec<u16> = value.encode_utf16().take(max_utf16_units).collect();
    String::from_utf16_lossy(&units)
}

/// Keep the decimal prefix accepted by the existing URL parameters.
fn decimal_prefix(text: &str) -> Option<i64> {
    let text = crate::trim_js(text);
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let count = digits.bytes().take_while(u8::is_ascii_digit).count();
    if count == 0 {
        return None;
    }
    let value = digits[..count].parse::<i64>().unwrap_or(i64::MAX);
    Some(if text.starts_with('-') { -value } else { value })
}

pub fn pagination(limit: Option<&str>, offset: Option<&str>) -> (i64, i64) {
    let limit = limit
        .and_then(decimal_prefix)
        .filter(|n| *n != 0)
        .unwrap_or(500);
    (
        limit.clamp(1, 500),
        offset.and_then(decimal_prefix).unwrap_or(0).max(0),
    )
}

/// Mirror `readTags`: missing/null is an empty list; a non-array or any
/// non-string item is invalid; items are JS-trimmed and blanks dropped.
pub fn read_tags(value: Option<&Value>) -> Option<Vec<String>> {
    match value {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(Value::Array(items)) => {
            let mut tags = Vec::new();
            for item in items {
                let tag = crate::trim_js(item.as_str()?);
                if !tag.is_empty() {
                    tags.push(tag.to_owned());
                }
            }
            Some(tags)
        }
        Some(_) => None,
    }
}

/// Mirror `firstCapViolation` over JS-trimmed UTF-16 lengths, in order.
pub fn first_cap_violation(fields: &[(&str, Option<&Value>, usize)]) -> Option<String> {
    for (label, value, max) in fields {
        if let Some(text) = value.and_then(Value::as_str) {
            if js_len(crate::trim_js(text)) > *max {
                return Some(format!("{label} is too long (max {max} characters)"));
            }
        }
    }
    None
}

/// Mirror `tagsCapViolation`.
pub fn tags_cap_violation(tags: &[String]) -> Option<String> {
    if tags.len() > 50 {
        return Some("Too many tags (max 50)".into());
    }
    if tags.iter().any(|tag| js_len(tag) > 50) {
        return Some("Tag is too long (max 50 characters)".into());
    }
    None
}

const CUSTOM_FIELD_TYPES: [&str; 6] = ["text", "long_text", "number", "date", "checkbox", "select"];

pub fn parse_custom_field_type(value: Option<&str>) -> Option<&'static str> {
    CUSTOM_FIELD_TYPES
        .iter()
        .find(|t| Some(**t) == value)
        .copied()
}

fn js_number(text: &str) -> Option<f64> {
    let text = text.replacen(',', ".", 1);
    let lower = text.to_ascii_lowercase();
    for (prefix, radix) in [("0x", 16), ("0b", 2), ("0o", 8)] {
        if let Some(digits) = lower.strip_prefix(prefix) {
            return i64::from_str_radix(digits, radix).ok().map(|v| v as f64);
        }
    }
    text.parse::<f64>().ok()
}

fn format_js_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        (value as i64).to_string()
    } else {
        value.to_string()
    }
}

/// Mirror `normalizeCustomFieldValue`.
pub fn normalize_custom_value(field_type: &str, value: Option<&Value>) -> Option<String> {
    if field_type == "checkbox" {
        let on = matches!(value, Some(Value::Bool(true)))
            || value.and_then(Value::as_str) == Some("true");
        return Some(if on { "true" } else { "false" }.into());
    }
    let trimmed = crate::trim_js(value.and_then(Value::as_str)?);
    if trimmed.is_empty() {
        return None;
    }
    match field_type {
        "number" => {
            let parsed = js_number(trimmed)?;
            parsed.is_finite().then(|| format_js_number(parsed))
        }
        "date" => {
            let well_formed = trimmed.len() == 10
                && trimmed.bytes().enumerate().all(|(i, b)| {
                    if i == 4 || i == 7 {
                        b == b'-'
                    } else {
                        b.is_ascii_digit()
                    }
                });
            well_formed.then(|| trimmed.to_owned())
        }
        "long_text" => Some(js_slice(trimmed, 4_000)),
        _ => Some(js_slice(trimmed, 500)),
    }
}

fn option_slug(label: &str) -> String {
    let mut slug = String::new();
    let mut in_separator = false;
    for c in label.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
            in_separator = false;
        } else if !in_separator && !slug.is_empty() {
            slug.push('-');
            in_separator = true;
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        label.to_owned()
    } else {
        slug.to_owned()
    }
}

/// The allowed `value`s of a stored custom-field options column, mirroring
/// `parseStoredCustomFieldOptions` (dedupe by slug, max 20 options).
pub fn stored_option_values(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw.filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    let Ok(parsed) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let labels: Vec<String> = match &parsed {
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::String(s) => crate::trim_js(s).to_owned(),
                _ => item
                    .get("label")
                    .and_then(Value::as_str)
                    .map(|s| crate::trim_js(s).to_owned())
                    .unwrap_or_default(),
            })
            .collect(),
        Value::String(s) => s.split('\n').map(str::to_owned).collect(),
        _ => Vec::new(),
    };

    let mut seen = HashSet::new();
    let mut values = Vec::new();
    for label in labels {
        let label = crate::trim_js(&label);
        if label.is_empty() {
            continue;
        }
        let slug = option_slug(label);
        if !seen.insert(slug.clone()) {
            continue;
        }
        values.push(js_slice(&slug, 80));
        if values.len() >= 20 {
            break;
        }
    }
    values
}

/// Imported rows can contain malformed or mixed JSON. Preserve valid strings verbatim.
pub fn stored_tags(raw: Option<&str>) -> Vec<String> {
    raw.and_then(|text| serde_json::from_str::<Vec<Value>>(text).ok())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| match item {
            Value::String(tag) => Some(tag),
            _ => None,
        })
        .collect()
}
