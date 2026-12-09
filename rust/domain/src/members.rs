use serde_json::Value;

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
