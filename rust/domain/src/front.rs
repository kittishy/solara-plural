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

fn iso_from_epoch_ms(ms: i64) -> String {
    // JS `new Date(ms).toISOString()` for the realistic year range:
    // expanded ±YYYYYY years outside 0000..=9999 are not reproduced.
    let days = ms.div_euclid(86_400_000);
    let day_ms = ms.rem_euclid(86_400_000);
    let hour = day_ms / 3_600_000;
    let minute = (day_ms % 3_600_000) / 60_000;
    let second = (day_ms % 60_000) / 1_000;
    let millis = day_ms % 1_000;
    // Civil-from-days (Hinnant), epoch shifted so 0000-03-01 is day 0.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

/// Port of the TS `createFrontSnapshotSignature` (`lib/front.ts`).
///
/// Canonical form is `JSON.stringify([id, memberIds, sortedTierEntries,
/// note?.trim() || null, new Date(startedAt).toISOString()])` — `started_at_ms`
/// is that instant as epoch milliseconds, so a JS `Date`/number/`toISOString`
/// string for the same instant yields the same signature. Tier entries are
/// `[key, tier]` pairs sorted by key; `None` tiers and an empty map both
/// serialize as `[]`, as do a `None`/blank note and `null`.
/// The hash is four seeded FNV-1a lanes over UTF-16 code units (`charCodeAt`,
/// Math.imul low 32 bits), rendered as `v1-` + 32 lowercase hex chars.
pub fn create_front_snapshot_signature(
    id: &str,
    member_ids: &[String],
    member_tiers: Option<&BTreeMap<String, String>>,
    note: Option<&str>,
    started_at_ms: i64,
) -> String {
    let tiers: Vec<(&String, &String)> = match member_tiers {
        // BTreeMap iteration is key-sorted (bytewise); the TS sorts with
        // `localeCompare`, which agrees for plain ASCII member IDs.
        Some(tiers) => tiers.iter().collect(),
        None => Vec::new(),
    };
    let note = note
        .map(trim_js)
        .filter(|text| !text.is_empty())
        .map_or(Value::Null, |text| Value::String(text.to_owned()));
    let canonical = Value::Array(vec![
        Value::String(id.to_owned()),
        Value::Array(
            member_ids
                .iter()
                .map(|member| Value::String(member.clone()))
                .collect(),
        ),
        Value::Array(
            tiers
                .iter()
                .map(|(member, tier)| {
                    Value::Array(vec![
                        Value::String((*member).clone()),
                        Value::String((*tier).clone()),
                    ])
                })
                .collect(),
        ),
        note,
        Value::String(iso_from_epoch_ms(started_at_ms)),
    ]);
    // Only strings/arrays/null: serialization cannot fail. serde_json's
    // escaping (quote, backslash, \b\f\n\r\t, \u00XX controls, literal
    // non-ASCII) matches JSON.stringify for valid UTF-8.
    let canonical = serde_json::to_string(&canonical).expect("front snapshot serializes");
    let mut lanes = [0x811c9dc5u32, 0x9e37_79b9, 0x85eb_ca6b, 0xc2b2_ae35];
    for code in canonical.encode_utf16() {
        for lane in &mut lanes {
            *lane = (*lane ^ u32::from(code)).wrapping_mul(0x0100_0193);
        }
    }
    format!(
        "v1-{:08x}{:08x}{:08x}{:08x}",
        lanes[0], lanes[1], lanes[2], lanes[3]
    )
}
