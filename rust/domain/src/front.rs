use crate::{check_length, require_record, trim_js, trimmed_nonempty};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};

const TIERS: [&str; 5] = ["primary", "cofront", "coconscious", "background", "guest"];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrontFields {
    pub member_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub member_tiers: Option<BTreeMap<String, String>>,
    // None is omitted. Some(None) explicitly clears an existing value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_front_id: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_front_signature: Option<Option<String>>,
}

fn expectation(body: &Map<String, Value>, key: &str) -> Result<Option<Option<String>>, String> {
    match body.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(id)) => Ok(Some(Some(id.clone()))),
        Some(_) => Err(format!("{key} must be a string or null")),
    }
}

fn js_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Object(_) => "[object Object]".to_owned(),
        Value::Array(values) => values
            .iter()
            .map(|v| {
                if v.is_null() {
                    String::new()
                } else {
                    js_string(v)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        _ => value.to_string(),
    }
}

pub fn normalize(body: &Value) -> Result<FrontFields, String> {
    let body = require_record(body)?;
    let note = body.get("note").and_then(Value::as_str);
    check_length(note.unwrap_or(""), "Note", 2_000)?;
    let expected_front_id = expectation(body, "expectedFrontId")?;
    let expected_front_signature = expectation(body, "expectedFrontSignature")?;
    let input_ids = body
        .get("memberIds")
        .and_then(Value::as_array)
        .filter(|ids| !ids.is_empty())
        .ok_or("memberIds must be a non-empty array")?;
    let mut seen = HashSet::new();
    let mut member_ids = Vec::new();
    for value in input_ids {
        let id = value
            .as_str()
            .map(trim_js)
            .filter(|s| !s.is_empty())
            .ok_or("memberIds must only include member IDs")?;
        if seen.insert(id) {
            member_ids.push(id.to_owned());
        }
    }
    let member_tiers = match body.get("memberTiers") {
        None | Some(Value::Null) => None,
        Some(Value::Object(tiers)) => {
            let mut checked = BTreeMap::new();
            for (id, value) in tiers {
                if !seen.contains(id.as_str()) {
                    return Err(format!(
                        "memberTiers references member \"{id}\" not in memberIds"
                    ));
                }
                let tier = value
                    .as_str()
                    .filter(|role| TIERS.contains(role))
                    .ok_or_else(|| {
                        format!(
                            "Invalid tier \"{}\" for member \"{id}\". Must be one of: {}",
                            js_string(value),
                            TIERS.join(", ")
                        )
                    })?;
                checked.insert(id.clone(), tier.to_string());
            }
            Some(checked)
        }
        Some(_) => {
            return Err("memberTiers must be an object mapping member IDs to tier values".into())
        }
    };
    Ok(FrontFields {
        member_ids,
        member_tiers,
        note: note.map(trimmed_nonempty),
        expected_front_id,
        expected_front_signature,
    })
}
