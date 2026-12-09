pub mod front;
pub mod notes;

use serde_json::Value;

// Match String.prototype.trim and String.length in the web routes.
// Rust's default whitespace also includes U+0085 and excludes U+FEFF.
pub fn trim_js(value: &str) -> &str {
    value.trim_matches(|c: char| (c.is_whitespace() && c != '\u{0085}') || c == '\u{feff}')
}

fn trimmed_nonempty(value: &str) -> Option<String> {
    let text = trim_js(value);
    (!text.is_empty()).then(|| text.to_owned())
}

fn check_length(value: &str, label: &str, max: usize) -> Result<(), String> {
    if trim_js(value).encode_utf16().count() > max {
        return Err(format!("{label} is too long (max {max} characters)"));
    }
    Ok(())
}

fn require_record(value: &Value) -> Result<&serde_json::Map<String, Value>, String> {
    value
        .as_object()
        .ok_or_else(|| "JSON payload must be an object".to_string())
}
pub mod members;
pub mod search;
