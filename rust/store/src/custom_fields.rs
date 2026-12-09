use serde::{Deserialize, Serialize};
use serde_json::Value;
use solara_domain::trim_js;
use sqlx::{FromRow, PgPool};
use std::collections::HashSet;
use uuid::Uuid;

/// Mirror `normalizeCustomFieldName`: a string, JS-trimmed with interior
/// whitespace runs collapsed to one space, 1..=80 UTF-16 code units.
pub fn normalize_custom_field_name(value: Option<&Value>) -> Option<String> {
    let raw = value.and_then(Value::as_str)?;
    let name = collapse_whitespace(trim_js(raw));
    let len = name.encode_utf16().count();
    (len > 0 && len <= 80).then_some(name)
}

/// Mirror `normalizeCustomFieldDescription`: JS-trimmed, capped at 180 UTF-16
/// code units, empty becomes `None`.
pub fn normalize_custom_field_description(value: Option<&Value>) -> Option<String> {
    let raw = value.and_then(Value::as_str)?;
    let trimmed = trim_js(raw);
    (!trimmed.is_empty()).then(|| js_slice(trimmed, 180))
}

const CUSTOM_FIELD_TYPES: [&str; 6] = ["text", "long_text", "number", "date", "checkbox", "select"];

/// Mirror `parseCustomFieldType`.
pub fn parse_custom_field_type(value: Option<&str>) -> Option<&'static str> {
    CUSTOM_FIELD_TYPES
        .iter()
        .find(|t| Some(**t) == value)
        .copied()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomFieldOption {
    pub label: String,
    pub value: String,
}

/// Mirror `parseCustomFieldOptions`: array entries (string, or object with a
/// string `label`) or a newline-separated string; labels are JS-trimmed,
/// skipped when empty, deduped by slug, capped at 20 options, label sliced to
/// 60 and value to 80 UTF-16 code units.
pub fn parse_custom_field_options(value: Option<&Value>) -> Vec<CustomFieldOption> {
    let labels: Vec<String> = match value {
        Some(Value::Array(items)) => items.iter().map(|e| option_label(e).to_owned()).collect(),
        Some(Value::String(text)) => text
            .split('\n')
            .map(|piece| trim_js(piece).to_owned())
            .collect(),
        _ => Vec::new(),
    };

    let mut seen = HashSet::new();
    let mut options = Vec::new();
    for label in &labels {
        let label = trim_js(label);
        if label.is_empty() {
            continue;
        }
        let slug = option_slug(label);
        if !seen.insert(slug.clone()) {
            continue;
        }
        options.push(CustomFieldOption {
            label: js_slice(label, 60),
            value: js_slice(&slug, 80),
        });
        if options.len() >= 20 {
            break;
        }
    }
    options
}

/// Mirror `parseStoredCustomFieldOptions`: empty or unparseable stored JSON
/// yields no options.
pub fn parse_stored_custom_field_options(value: Option<&str>) -> Vec<CustomFieldOption> {
    let Some(raw) = value.filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    match serde_json::from_str::<Value>(raw) {
        Ok(parsed) => parse_custom_field_options(Some(&parsed)),
        Err(_) => Vec::new(),
    }
}

/// Mirror `serializeCustomFieldOptions`: JSON string, or `None` when empty.
pub fn serialize_custom_field_options(options: &[CustomFieldOption]) -> Option<String> {
    (!options.is_empty()).then(|| serde_json::to_string(options).unwrap_or_default())
}

fn option_label(entry: &Value) -> &str {
    if let Some(text) = entry.as_str() {
        return trim_js(text);
    }
    entry
        .get("label")
        .and_then(Value::as_str)
        .map(trim_js)
        .unwrap_or("")
}

/// `label.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '')`,
/// falling back to the label itself when nothing alphanumeric remains.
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
    let slug = slug.strip_suffix('-').unwrap_or(&slug);
    if slug.is_empty() {
        label.to_owned()
    } else {
        slug.to_owned()
    }
}

fn is_js_whitespace(c: char) -> bool {
    (c.is_whitespace() && c != '\u{0085}') || c == '\u{feff}'
}

fn collapse_whitespace(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut in_whitespace = false;
    for c in value.chars() {
        if is_js_whitespace(c) {
            in_whitespace = true;
        } else {
            if in_whitespace && !out.is_empty() {
                out.push(' ');
            }
            in_whitespace = false;
            out.push(c);
        }
    }
    out
}

fn js_slice(value: &str, max_utf16_units: usize) -> String {
    let units: Vec<u16> = value.encode_utf16().take(max_utf16_units).collect();
    String::from_utf16_lossy(&units)
}

/// Response row mirroring the TS handlers: every `customFields` column in
/// schema order, with `options` replaced by the parsed option list.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomField {
    pub id: String,
    pub system_id: String,
    pub name: String,
    pub description: Option<String>,
    #[serde(rename = "type")]
    pub field_type: String,
    pub options: Vec<CustomFieldOption>,
    pub sort_order: i32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(FromRow)]
struct CustomFieldRow {
    id: String,
    system_id: String,
    name: String,
    description: Option<String>,
    #[sqlx(rename = "type")]
    field_type: String,
    options: Option<String>,
    sort_order: i32,
    created_at: String,
    updated_at: String,
}

impl From<CustomFieldRow> for CustomField {
    fn from(row: CustomFieldRow) -> Self {
        Self {
            id: row.id,
            system_id: row.system_id,
            name: row.name,
            description: row.description,
            field_type: row.field_type,
            options: parse_stored_custom_field_options(row.options.as_deref()),
            sort_order: row.sort_order,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

pub struct NewCustomField {
    pub name: String,
    pub description: Option<String>,
    pub field_type: String,
    pub options: Vec<CustomFieldOption>,
}

const ISO_UTC: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";
const COLUMNS: &str = "id, system_id, name, description, type, options, sort_order";

pub async fn list(pool: &PgPool, owner: &str) -> Result<Vec<CustomField>, sqlx::Error> {
    let rows: Vec<CustomFieldRow> = sqlx::query_as(&format!(
        "SELECT {COLUMNS},
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', {ISO_UTC}) AS updated_at
         FROM custom_fields WHERE system_id = $1 ORDER BY sort_order ASC, created_at ASC"
    ))
    .bind(owner)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(CustomField::from).collect())
}

pub async fn get(pool: &PgPool, owner: &str, id: &str) -> Result<Option<CustomField>, sqlx::Error> {
    let row: Option<CustomFieldRow> = sqlx::query_as(&format!(
        "SELECT {COLUMNS},
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', {ISO_UTC}) AS updated_at
         FROM custom_fields WHERE id = $1 AND system_id = $2"
    ))
    .bind(id)
    .bind(owner)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(CustomField::from))
}

pub async fn create(
    pool: &PgPool,
    owner: &str,
    new: &NewCustomField,
) -> Result<CustomField, sqlx::Error> {
    let id = Uuid::new_v4().simple().to_string();
    let row: CustomFieldRow = sqlx::query_as(&format!(
        "INSERT INTO custom_fields (id, system_id, name, description, type, options, sort_order, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6,
                 (SELECT COALESCE(MAX(sort_order), -1) + 1 FROM custom_fields WHERE system_id = $2),
                 now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC')
         RETURNING {COLUMNS},
                   to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                   to_char(updated_at AT TIME ZONE 'UTC', {ISO_UTC}) AS updated_at"
    ))
    .bind(&id)
    .bind(owner)
    .bind(&new.name)
    .bind(&new.description)
    .bind(&new.field_type)
    .bind(serialize_custom_field_options(&new.options))
    .fetch_one(pool)
    .await?;
    let mut field = CustomField::from(row);
    // The TS handlers return the options they parsed, not a re-parse of the
    // stored JSON.
    field.options = new.options.clone();
    Ok(field)
}

pub async fn update(
    pool: &PgPool,
    owner: &str,
    id: &str,
    new: &NewCustomField,
) -> Result<Option<CustomField>, sqlx::Error> {
    let row: Option<CustomFieldRow> = sqlx::query_as(&format!(
        "UPDATE custom_fields
         SET name = $3, description = $4, type = $5, options = $6,
             updated_at = now() AT TIME ZONE 'UTC'
         WHERE id = $1 AND system_id = $2
         RETURNING {COLUMNS},
                   to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at,
                   to_char(updated_at AT TIME ZONE 'UTC', {ISO_UTC}) AS updated_at"
    ))
    .bind(id)
    .bind(owner)
    .bind(&new.name)
    .bind(&new.description)
    .bind(&new.field_type)
    .bind(serialize_custom_field_options(&new.options))
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|row| {
        let mut field = CustomField::from(row);
        field.options = new.options.clone();
        field
    }))
}

/// Deletes the field and, like the TS handler, its stored member values.
pub async fn delete(pool: &PgPool, owner: &str, id: &str) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let result = sqlx::query("DELETE FROM custom_fields WHERE id = $1 AND system_id = $2")
        .bind(id)
        .bind(owner)
        .execute(&mut *tx)
        .await?;
    if result.rows_affected() == 0 {
        return Ok(false);
    }
    sqlx::query("DELETE FROM member_field_values WHERE field_id = $1 AND system_id = $2")
        .bind(id)
        .bind(owner)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}
