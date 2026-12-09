use crate::{check_length, require_record, trim_js, trimmed_nonempty};
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Create,
    Update,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteFields {
    pub title: Option<String>,
    pub content: String,
    pub category: Option<String>,
    // Missing during an update preserves the previous member; null clears it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub member_id: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_private: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_pinned: Option<bool>,
}

/// Normalize a note before its owner and linked member are checked by the server.
pub fn normalize(body: &Value, mode: Mode) -> Result<NoteFields, String> {
    let body = require_record(body)?;
    let content = body
        .get("content")
        .and_then(Value::as_str)
        .map(trim_js)
        .filter(|text| !text.is_empty())
        .ok_or("Content is required")?;
    let title = body.get("title").and_then(Value::as_str);
    let category = body.get("category").and_then(Value::as_str);
    check_length(title.unwrap_or(""), "Title", 200)?;
    check_length(content, "Content", 20_000)?;
    check_length(category.unwrap_or(""), "Category", 50)?;
    let member_id = match body.get("memberId") {
        None if mode == Mode::Update => None,
        None | Some(Value::Null) => Some(None),
        Some(Value::String(id)) => Some(trimmed_nonempty(id)),
        Some(_) => return Err("memberId must be a string or null".into()),
    };
    let private = body.get("isPrivate").and_then(Value::as_bool);
    Ok(NoteFields {
        title: title.and_then(trimmed_nonempty),
        content: content.to_owned(),
        // Existing note writes check the trimmed length but store the category verbatim.
        category: category.map(str::to_owned),
        member_id,
        is_private: if mode == Mode::Create {
            Some(private.unwrap_or(true))
        } else {
            private
        },
        is_pinned: body.get("isPinned").and_then(Value::as_bool),
    })
}
