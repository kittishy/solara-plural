use chrono::NaiveDateTime;
use serde::Serialize;
use serde_json::{Map, Value};
use solara_domain::trim_js;
use sqlx::{FromRow, PgConnection, PgPool};
use std::collections::{BTreeSet, HashMap, HashSet};
use thiserror::Error;
use uuid::Uuid;

/// Failure modes of [`import_bundle`]. The two client-facing variants carry
/// the exact TS messages from `app/api/import/route.ts`; the HTTP layer maps
/// them to 400 and database failures to 503.
#[derive(Debug, Error)]
pub enum ImportError {
    #[error("Invalid JSON file. Choose a Solara export or a member array.")]
    InvalidJson,
    #[error(
        "Invalid file format. Expected a Solara export ({{ members: [...] }}) or a bare member array ([...])."
    )]
    InvalidFormat,
    #[error("Database request failed")]
    Database(#[from] sqlx::Error),
}

/// Member counts and name diagnostics returned by `POST /api/import`,
/// mirroring the TS `ok({...})` payload (keys and order included).
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub imported: usize,
    pub updated: usize,
    pub skipped: usize,
    pub duplicates_detected: usize,
    pub names: Vec<String>,
    pub imported_names: Vec<String>,
    pub updated_names: Vec<String>,
    pub skipped_names: Vec<String>,
    pub duplicate_names: Vec<String>,
}

const SHORT_LIST_LIMIT: usize = 20;

#[derive(Clone, Copy, PartialEq, Eq)]
enum DedupeMode {
    Strict,
    Smart,
}

#[derive(Clone, Copy)]
struct OverrideFields {
    name: bool,
    pronouns: bool,
    description: bool,
    avatar_url: bool,
    color: bool,
    role: bool,
    tags: bool,
    notes: bool,
}

impl Default for OverrideFields {
    fn default() -> Self {
        Self {
            name: true,
            pronouns: true,
            description: true,
            avatar_url: true,
            color: true,
            role: true,
            tags: true,
            notes: true,
        }
    }
}

struct ParsedImportOptions {
    import_new_members: bool,
    update_existing_members: bool,
    dedupe_mode: DedupeMode,
    override_fields: OverrideFields,
}

fn is_record(value: &Value) -> bool {
    value.is_object()
}

fn parse_boolean_with_default(value: Option<&Value>, fallback: bool) -> bool {
    value.and_then(Value::as_bool).unwrap_or(fallback)
}

fn parse_dedupe_mode(
    value: Option<&Value>,
    smart_duplicate_detection: Option<&Value>,
) -> DedupeMode {
    if let Some(mode) = value.and_then(Value::as_str) {
        match mode {
            "strict" => return DedupeMode::Strict,
            "smart" => return DedupeMode::Smart,
            _ => {}
        }
    }
    match smart_duplicate_detection.and_then(Value::as_bool) {
        Some(true) => DedupeMode::Smart,
        Some(false) => DedupeMode::Strict,
        None => DedupeMode::Smart,
    }
}

fn parse_override_fields(value: Option<&Value>) -> OverrideFields {
    let defaults = OverrideFields::default();
    let Some(raw) = value.filter(|candidate| candidate.is_object()) else {
        return defaults;
    };
    let avatar_value = match raw.get("avatarUrl") {
        Some(flag @ Value::Bool(_)) => Some(flag),
        _ => raw.get("avatar"),
    };
    OverrideFields {
        name: parse_boolean_with_default(raw.get("name"), defaults.name),
        pronouns: parse_boolean_with_default(raw.get("pronouns"), defaults.pronouns),
        description: parse_boolean_with_default(raw.get("description"), defaults.description),
        avatar_url: parse_boolean_with_default(avatar_value, defaults.avatar_url),
        color: parse_boolean_with_default(raw.get("color"), defaults.color),
        role: parse_boolean_with_default(raw.get("role"), defaults.role),
        tags: parse_boolean_with_default(raw.get("tags"), defaults.tags),
        notes: parse_boolean_with_default(raw.get("notes"), defaults.notes),
    }
}

/// Mirror TS `parseImportOptions`: a non-record body (the bare-array format)
/// yields defaults; otherwise `importOptions` (when a record) replaces the
/// top-level object as the options source.
fn parse_import_options(body: &Value) -> ParsedImportOptions {
    let defaults = || ParsedImportOptions {
        import_new_members: true,
        update_existing_members: true,
        dedupe_mode: DedupeMode::Smart,
        override_fields: OverrideFields::default(),
    };
    if !is_record(body) {
        return defaults();
    }
    let source: &Value = match body.get("importOptions") {
        Some(nested @ Value::Object(_)) => nested,
        _ => body,
    };
    let overrides = match source.get("overrideFields") {
        Some(value @ Value::Object(_)) => Some(value),
        // TS `??` coalesces null/undefined to `overrides`; a present
        // non-record non-null value is passed to parseOverrideFields, which
        // falls back to defaults, so only the null/absent case falls through.
        Some(Value::Null) | None => source.get("overrides"),
        present => present,
    };
    ParsedImportOptions {
        import_new_members: parse_boolean_with_default(source.get("importNewMembers"), true),
        update_existing_members: parse_boolean_with_default(
            source.get("updateExistingMembers"),
            true,
        ),
        dedupe_mode: parse_dedupe_mode(
            source.get("dedupeMode"),
            source.get("smartDuplicateDetection"),
        ),
        override_fields: parse_override_fields(overrides),
    }
}

/// One imported member object. String fields keep the absent-vs-present
/// distinction TS relies on (`undefined` vs `null`): `None` means the key was
/// absent, `Some(None)` means present-but-null (or non-string, which the TS
/// types exclude and other Rust handlers read as null).
#[derive(Clone)]
struct ImportedMember {
    name: String,
    pronouns: Option<Option<String>>,
    avatar_url: Option<Option<String>>,
    description: Option<Option<String>>,
    color: Option<Option<String>>,
    role: Option<Option<String>>,
    notes: Option<Option<String>>,
    tags: Option<Value>,
    is_archived: Option<Value>,
    id: Option<String>,
}

fn present_string(object: &Map<String, Value>, key: &str) -> Option<Option<String>> {
    match object.get(key) {
        None => None,
        Some(Value::String(text)) => Some(Some(text.clone())),
        Some(_) => Some(None),
    }
}

fn parse_imported_member(value: &Value) -> Option<ImportedMember> {
    let object = value.as_object()?;
    let name = object.get("name")?.as_str()?.to_owned();
    Some(ImportedMember {
        name,
        pronouns: present_string(object, "pronouns"),
        avatar_url: present_string(object, "avatarUrl"),
        description: present_string(object, "description"),
        color: present_string(object, "color"),
        role: present_string(object, "role"),
        notes: present_string(object, "notes"),
        tags: object.get("tags").cloned(),
        is_archived: object.get("isArchived").cloned(),
        id: object.get("id").and_then(Value::as_str).map(str::to_owned),
    })
}

/// Truthiness of a stored string in TS terms: non-null and non-empty.
fn truthy_stored(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|text| !text.is_empty())
}

fn pick_updated_value(
    existing: &Option<String>,
    imported: &Option<Option<String>>,
    allow_override: bool,
) -> Option<String> {
    let Some(imported) = imported else {
        return existing.clone();
    };
    if allow_override {
        return imported.clone();
    }
    truthy_stored(existing).map_or_else(|| imported.clone(), |kept| Some(kept.to_owned()))
}

/// Mirror `coerceImportedTags`: `undefined` (absent or uncoercible) is kept
/// distinct from `null`, and arrays/JSON/comma strings yield string lists
/// with non-strings filtered out (no trimming).
enum CoercedTags {
    Undefined,
    Null,
    Tags(Vec<String>),
}

fn string_items(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

fn coerce_imported_tags(raw: Option<&Value>) -> CoercedTags {
    let Some(value) = raw else {
        return CoercedTags::Undefined;
    };
    match value {
        Value::Null => CoercedTags::Null,
        Value::Array(items) => CoercedTags::Tags(string_items(items)),
        Value::String(text) => {
            let trimmed = trim_js(text);
            if trimmed.is_empty() {
                return CoercedTags::Tags(Vec::new());
            }
            match serde_json::from_str::<Value>(trimmed) {
                Ok(Value::Array(items)) => CoercedTags::Tags(string_items(&items)),
                Ok(_) => CoercedTags::Undefined,
                Err(_) => CoercedTags::Tags(
                    trimmed
                        .split(',')
                        .map(trim_js)
                        .filter(|tag| !tag.is_empty())
                        .map(str::to_owned)
                        .collect(),
                ),
            }
        }
        _ => CoercedTags::Undefined,
    }
}

fn coerced_tags_json(raw: Option<&Value>) -> Option<String> {
    match coerce_imported_tags(raw) {
        CoercedTags::Tags(tags) => Some(serde_json::to_string(&tags).unwrap_or_default()),
        CoercedTags::Undefined | CoercedTags::Null => None,
    }
}

fn pick_updated_tags(
    existing_json: &Option<String>,
    imported_raw: Option<&Value>,
    allow_override: bool,
) -> Option<String> {
    if imported_raw.is_none() {
        return existing_json.clone();
    }
    let next_value = coerced_tags_json(imported_raw);
    if allow_override {
        return next_value;
    }
    truthy_stored(existing_json).map_or(next_value, |kept| Some(kept.to_owned()))
}

/// Tags stored for a newly inserted member. Arrays are stored verbatim
/// (element types preserved) so an export bundle round-trips through import
/// exactly as `export.rs` emitted it (`["calm", 5]` stays `["calm", 5]`);
/// every other shape follows the TS `coerceImportedTags` result.
fn insert_tags_json(raw: Option<&Value>) -> Option<String> {
    match raw {
        Some(value @ Value::Array(_)) => Some(serde_json::to_string(value).unwrap_or_default()),
        _ => coerced_tags_json(raw),
    }
}

/// Archived flag carried by a bundle member (`1`/`true` in exports);
/// anything else, including absence, is active.
fn archived_value(raw: Option<&Value>) -> i32 {
    match raw {
        Some(Value::Bool(flag)) => i32::from(*flag),
        Some(Value::Number(number)) => i32::from(
            number.as_i64().is_some_and(|value| value != 0)
                || number.as_f64().is_some_and(|value| value != 0.0),
        ),
        _ => 0,
    }
}

fn short_list(names: &[String]) -> Vec<String> {
    names.iter().take(SHORT_LIST_LIMIT).cloned().collect()
}

fn unique_names(names: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    names
        .iter()
        .filter(|name| seen.insert((*name).clone()))
        .cloned()
        .collect()
}

// ---------------------------------------------------------------------------
// Dedupe normalization (lib/import/member-dedupe.ts)
// ---------------------------------------------------------------------------

/// Whitespace the JS `trim`/`\s` classes treat as space.
fn is_js_whitespace(c: char) -> bool {
    (c.is_whitespace() && c != '\u{0085}') || c == '\u{feff}'
}

/// Base letter for characters with a canonical NFD decomposition into an
/// ASCII/Greek/Cyrillic base plus combining marks in U+0300..=U+036F (the
/// range TS strips). Full NFD would need a Unicode-normalization dependency
/// this crate does not have; the Latin/Greek/Cyrillic ranges below cover the
/// accented names dedupe is meant to fold, and combining marks already
/// present in the input are stripped by the caller.
fn decomposed_base(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{00c0}'..='\u{00c5}' => "A",
        '\u{00c7}' => "C",
        '\u{00c8}'..='\u{00cb}' => "E",
        '\u{00cc}'..='\u{00cf}' => "I",
        '\u{00d1}' => "N",
        '\u{00d2}'..='\u{00d6}' => "O",
        '\u{00d9}'..='\u{00dc}' => "U",
        '\u{00dd}' => "Y",
        '\u{00e0}'..='\u{00e5}' => "a",
        '\u{00e7}' => "c",
        '\u{00e8}'..='\u{00eb}' => "e",
        '\u{00ec}'..='\u{00ef}' => "i",
        '\u{00f1}' => "n",
        '\u{00f2}'..='\u{00f6}' => "o",
        '\u{00f9}'..='\u{00fc}' => "u",
        '\u{00fd}' | '\u{00ff}' => "y",
        // Latin Extended-A ranges cover both cases; the caller lowercases.
        '\u{0100}'..='\u{0105}' => "A",
        '\u{0106}'..='\u{010d}' => "C",
        '\u{010e}'..='\u{010f}' => "D",
        '\u{0112}'..='\u{011b}' => "E",
        '\u{011c}'..='\u{011f}' => "G",
        '\u{0124}'..='\u{0125}' => "H",
        '\u{0128}'..='\u{012d}' | '\u{0130}' => "I",
        '\u{0134}'..='\u{0135}' => "J",
        '\u{0136}'..='\u{0137}' => "K",
        '\u{0139}'..='\u{0140}' => "L",
        '\u{0143}'..='\u{0148}' => "N",
        '\u{014c}'..='\u{0151}' => "O",
        '\u{0154}'..='\u{0159}' => "R",
        '\u{015a}'..='\u{0161}' | '\u{0218}'..='\u{0219}' => "S",
        '\u{0162}'..='\u{0165}' | '\u{021a}'..='\u{021b}' => "T",
        '\u{0168}'..='\u{0173}' => "U",
        '\u{0174}'..='\u{0178}' => "Y",
        '\u{0179}'..='\u{017e}' => "Z",
        '\u{0386}' => "\u{0391}",
        '\u{0388}' => "\u{0395}",
        '\u{0389}' => "\u{0397}",
        '\u{038a}' | '\u{03aa}' => "\u{0399}",
        '\u{038c}' => "\u{039f}",
        '\u{038e}' | '\u{03ab}' => "\u{03a5}",
        '\u{038f}' => "\u{03a9}",
        '\u{03ac}' => "\u{03b1}",
        '\u{03ad}' => "\u{03b5}",
        '\u{03ae}' => "\u{03b7}",
        '\u{03af}' | '\u{03b0}' => "\u{03b9}",
        '\u{03cc}' => "\u{03bf}",
        '\u{03cd}' | '\u{03cb}' => "\u{03c5}",
        '\u{03ce}' => "\u{03c9}",
        '\u{0400}' => "\u{0415}",
        '\u{040d}' => "\u{0418}",
        '\u{040c}' => "\u{041a}",
        '\u{040e}' => "\u{0423}",
        '\u{0450}' => "\u{0435}",
        '\u{045d}' => "\u{0438}",
        '\u{045c}' => "\u{043a}",
        '\u{045e}' => "\u{0443}",
        _ => return None,
    })
}

/// Mirror `normalizeBase`: strip diacritics, lowercase, collapse whitespace
/// runs to one space, trim.
fn normalize_base(input: &str) -> String {
    let mut decomposed = String::with_capacity(input.len());
    for c in input.chars() {
        if ('\u{0300}'..='\u{036f}').contains(&c) {
            continue;
        }
        match decomposed_base(c) {
            Some(base) => decomposed.push_str(base),
            None => decomposed.push(c),
        }
    }
    let lowered = decomposed.to_lowercase();
    let mut out = String::with_capacity(lowered.len());
    let mut pending_space = false;
    for c in lowered.chars() {
        if is_js_whitespace(c) {
            if !out.is_empty() {
                pending_space = true;
            }
        } else {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(c);
        }
    }
    out
}

fn normalize_optional_text(value: Option<&str>) -> Option<String> {
    let normalized = normalize_base(value?);
    (!normalized.is_empty()).then_some(normalized)
}

/// Mirror `normalizeTags`: string items only, normalized, de-duplicated and
/// sorted.
fn normalize_tags(items: &[String]) -> Vec<String> {
    let mut unique = BTreeSet::new();
    for tag in items {
        let normalized = normalize_base(tag);
        if !normalized.is_empty() {
            unique.insert(normalized);
        }
    }
    unique.into_iter().collect()
}

fn normalized_tags_of(raw: Option<&Value>) -> Vec<String> {
    match coerce_imported_tags(raw) {
        CoercedTags::Tags(tags) => normalize_tags(&tags),
        CoercedTags::Undefined | CoercedTags::Null => Vec::new(),
    }
}

struct NormalizedMember {
    name: String,
    pronouns: Option<String>,
    role: Option<String>,
    tags: Vec<String>,
}

fn normalize_imported(member: &ImportedMember) -> NormalizedMember {
    NormalizedMember {
        name: normalize_base(&member.name),
        pronouns: normalize_optional_text(member.pronouns.as_ref().and_then(Option::as_deref)),
        role: normalize_optional_text(member.role.as_ref().and_then(Option::as_deref)),
        tags: normalized_tags_of(member.tags.as_ref()),
    }
}

#[derive(Clone, FromRow)]
struct ExistingMember {
    id: String,
    name: String,
    pronouns: Option<String>,
    role: Option<String>,
    tags: Option<String>,
    description: Option<String>,
    avatar_url: Option<String>,
    color: Option<String>,
    notes: Option<String>,
}

fn normalize_existing(member: &ExistingMember) -> NormalizedMember {
    NormalizedMember {
        name: normalize_base(&member.name),
        pronouns: normalize_optional_text(member.pronouns.as_deref()),
        role: normalize_optional_text(member.role.as_deref()),
        tags: normalize_tags(&solara_domain::members::stored_tags(member.tags.as_deref())),
    }
}

fn score_smart_match(imported: &NormalizedMember, candidate: &NormalizedMember) -> (i32, i32) {
    let mut score = 0;
    let mut conflicts = 0;
    if let (Some(a), Some(b)) = (&imported.pronouns, &candidate.pronouns) {
        if a == b {
            score += 2;
        } else {
            conflicts += 1;
        }
    }
    if let (Some(a), Some(b)) = (&imported.role, &candidate.role) {
        if a == b {
            score += 2;
        } else {
            conflicts += 1;
        }
    }
    if !imported.tags.is_empty() && !candidate.tags.is_empty() {
        let candidate_set: HashSet<&str> = candidate.tags.iter().map(String::as_str).collect();
        if imported
            .tags
            .iter()
            .any(|tag| candidate_set.contains(tag.as_str()))
        {
            score += 1;
        } else {
            conflicts += 1;
        }
    }
    (score, conflicts)
}

fn is_strict_match(imported: &NormalizedMember, candidate: &NormalizedMember) -> bool {
    !imported.name.is_empty() && imported.name == candidate.name
}

fn is_smart_match(imported: &NormalizedMember, candidate: &NormalizedMember) -> bool {
    if !is_strict_match(imported, candidate) {
        return false;
    }
    let has_metadata =
        imported.pronouns.is_some() || imported.role.is_some() || !imported.tags.is_empty();
    if !has_metadata {
        return true;
    }
    let (score, conflicts) = score_smart_match(imported, candidate);
    // Metadata conflicts with no positive corroboration are not a match.
    !(conflicts > 0 && score == 0)
}

/// Index into `existing` of the dedupe match, mirroring
/// `findMatchingExistingMember`.
fn find_matching_existing(
    imported: &NormalizedMember,
    existing: &[ExistingMember],
    mode: DedupeMode,
) -> Option<usize> {
    if imported.name.is_empty() {
        return None;
    }
    let same_name: Vec<usize> = existing
        .iter()
        .enumerate()
        .filter(|(_, member)| normalize_existing(member).name == imported.name)
        .map(|(index, _)| index)
        .collect();
    if same_name.is_empty() {
        return None;
    }
    if mode == DedupeMode::Strict {
        return same_name.first().copied();
    }
    let mut best: Option<usize> = None;
    let mut best_score = -1;
    let mut has_tie = false;
    for index in same_name {
        let candidate = normalize_existing(&existing[index]);
        if !is_smart_match(imported, &candidate) {
            continue;
        }
        let (score, _) = score_smart_match(imported, &candidate);
        if score > best_score {
            best = Some(index);
            best_score = score;
            has_tie = false;
        } else if score == best_score {
            has_tie = true;
        }
    }
    // Ambiguous smart matches are treated as no confident match.
    if has_tie && best_score > 0 {
        return None;
    }
    best
}

fn find_duplicate_inside_import(
    imported: &NormalizedMember,
    accepted: &[ImportedMember],
    mode: DedupeMode,
) -> bool {
    if imported.name.is_empty() {
        return false;
    }
    accepted.iter().any(|candidate_input| {
        let candidate = normalize_imported(candidate_input);
        match mode {
            DedupeMode::Strict => is_strict_match(imported, &candidate),
            DedupeMode::Smart => is_smart_match(imported, &candidate),
        }
    })
}

fn present_value(field: &Option<Option<String>>) -> Option<String> {
    field.clone().flatten()
}

fn remember_member_id(map: &mut HashMap<String, String>, member: &ImportedMember, new_id: &str) {
    if let Some(old_id) = &member.id {
        map.entry(old_id.clone())
            .or_insert_with(|| new_id.to_owned());
    }
}

/// Import the sections a full Solara export carries beyond `members`
/// (`frontHistory`, `notes`, `customFields`, `integrations`). TS reads only
/// `members` (see module docs on `import_bundle`); these sections are
/// restored with fresh ids and member/field references remapped through the
/// member pass, so a bundle re-enters a clean system. The `system` and
/// `social` sections are never imported: ownership comes from the session
/// and social rows name other systems. Malformed rows are skipped silently,
/// like malformed member entries in TS.
async fn import_dependent_sections(
    connection: &mut PgConnection,
    system_id: &str,
    body: &Map<String, Value>,
    member_map: &HashMap<String, String>,
) -> Result<(), ImportError> {
    import_custom_fields(connection, system_id, body, member_map).await?;
    import_notes(connection, system_id, body, member_map).await?;
    import_front_history(connection, system_id, body, member_map).await?;
    import_external_links(connection, system_id, body, member_map).await?;
    Ok(())
}

fn section_items<'a>(body: &'a Map<String, Value>, key: &str) -> Option<&'a Vec<Value>> {
    body.get(key).and_then(Value::as_array)
}

fn parse_timestamp(value: Option<&Value>) -> Option<NaiveDateTime> {
    let text = value.and_then(Value::as_str)?;
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(text) {
        return Some(parsed.naive_utc());
    }
    NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S%.f").ok()
}

fn timestamp_field(object: &Map<String, Value>, key: &str) -> Option<NaiveDateTime> {
    parse_timestamp(object.get(key))
}

fn optional_string(object: &Map<String, Value>, key: &str) -> Option<String> {
    object.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn flag_value(object: &Map<String, Value>, key: &str, fallback: i32) -> i32 {
    match object.get(key) {
        Some(_) => archived_value(object.get(key)),
        None => fallback,
    }
}

async fn import_custom_fields(
    connection: &mut PgConnection,
    system_id: &str,
    body: &Map<String, Value>,
    member_map: &HashMap<String, String>,
) -> Result<(), ImportError> {
    let Some(custom_fields) = body.get("customFields").and_then(Value::as_object) else {
        return Ok(());
    };
    let mut field_map: HashMap<String, String> = HashMap::new();
    if let Some(definitions) = custom_fields.get("definitions").and_then(Value::as_array) {
        for definition in definitions {
            let Some(object) = definition.as_object() else {
                continue;
            };
            let Some(name) = optional_string(object, "name") else {
                continue;
            };
            let new_id = Uuid::new_v4().simple().to_string();
            let field_type = optional_string(object, "type")
                .and_then(|raw| {
                    crate::custom_fields::parse_custom_field_type(Some(&raw)).map(str::to_owned)
                })
                .unwrap_or_else(|| "text".to_owned());
            let options = match object.get("options") {
                Some(value @ Value::Array(_)) => {
                    Some(serde_json::to_string(value).unwrap_or_default())
                }
                Some(Value::String(text)) => Some(text.clone()),
                _ => None,
            };
            let sort_order = object
                .get("sortOrder")
                .and_then(Value::as_i64)
                .map(|value| value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32)
                .unwrap_or(0);
            sqlx::query(
                "INSERT INTO custom_fields (id, system_id, name, description, type, options, sort_order, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7,
                         COALESCE($8, now() AT TIME ZONE 'UTC'), COALESCE($9, now() AT TIME ZONE 'UTC'))",
            )
            .bind(&new_id)
            .bind(system_id)
            .bind(&name)
            .bind(optional_string(object, "description"))
            .bind(&field_type)
            .bind(options)
            .bind(sort_order)
            .bind(timestamp_field(object, "createdAt"))
            .bind(timestamp_field(object, "updatedAt"))
            .execute(&mut *connection)
            .await?;
            if let Some(old_id) = definition.get("id").and_then(Value::as_str) {
                field_map.entry(old_id.to_owned()).or_insert(new_id);
            }
        }
    }
    if let Some(values) = custom_fields.get("memberValues").and_then(Value::as_array) {
        for entry in values {
            let Some(object) = entry.as_object() else {
                continue;
            };
            let (Some(old_member), Some(old_field)) = (
                object.get("memberId").and_then(Value::as_str),
                object.get("fieldId").and_then(Value::as_str),
            ) else {
                continue;
            };
            let (Some(member_id), Some(field_id)) =
                (member_map.get(old_member), field_map.get(old_field))
            else {
                continue;
            };
            let new_id = Uuid::new_v4().simple().to_string();
            sqlx::query(
                "INSERT INTO member_field_values (id, system_id, member_id, field_id, value, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5,
                         COALESCE($6, now() AT TIME ZONE 'UTC'), COALESCE($7, now() AT TIME ZONE 'UTC'))",
            )
            .bind(&new_id)
            .bind(system_id)
            .bind(member_id)
            .bind(field_id)
            .bind(optional_string(object, "value"))
            .bind(timestamp_field(object, "createdAt"))
            .bind(timestamp_field(object, "updatedAt"))
            .execute(&mut *connection)
            .await?;
        }
    }
    Ok(())
}

async fn import_notes(
    connection: &mut PgConnection,
    system_id: &str,
    body: &Map<String, Value>,
    member_map: &HashMap<String, String>,
) -> Result<(), ImportError> {
    let Some(notes) = section_items(body, "notes") else {
        return Ok(());
    };
    for entry in notes {
        let Some(object) = entry.as_object() else {
            continue;
        };
        let Some(content) = optional_string(object, "content") else {
            continue;
        };
        // A dangling member reference drops the link, not the note.
        let member_id = object
            .get("memberId")
            .and_then(Value::as_str)
            .and_then(|old| member_map.get(old))
            .cloned();
        let new_id = Uuid::new_v4().simple().to_string();
        sqlx::query(
            "INSERT INTO system_notes (id, system_id, member_id, title, content, category, is_private, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7,
                     COALESCE($8, now() AT TIME ZONE 'UTC'), COALESCE($9, now() AT TIME ZONE 'UTC'))",
        )
        .bind(&new_id)
        .bind(system_id)
        .bind(member_id)
        .bind(optional_string(object, "title"))
        .bind(&content)
        .bind(optional_string(object, "category"))
        .bind(flag_value(object, "isPrivate", 1))
        .bind(timestamp_field(object, "createdAt"))
        .bind(timestamp_field(object, "updatedAt"))
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}

fn remap_member_tiers(raw: Option<&Value>, member_map: &HashMap<String, String>) -> Option<String> {
    match raw {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => {
            let Ok(parsed) = serde_json::from_str::<Value>(text) else {
                return Some(text.clone());
            };
            remap_tiers_value(&parsed, member_map).or_else(|| Some(text.clone()))
        }
        Some(value) => remap_tiers_value(value, member_map),
    }
}

fn remap_tiers_value(value: &Value, member_map: &HashMap<String, String>) -> Option<String> {
    let object = value.as_object()?;
    let mut remapped = Map::new();
    for (old_id, tier) in object {
        if let Some(new_id) = member_map.get(old_id) {
            remapped.insert(new_id.clone(), tier.clone());
        }
    }
    Some(serde_json::to_string(&Value::Object(remapped)).unwrap_or_default())
}

async fn import_front_history(
    connection: &mut PgConnection,
    system_id: &str,
    body: &Map<String, Value>,
    member_map: &HashMap<String, String>,
) -> Result<(), ImportError> {
    let Some(entries) = section_items(body, "frontHistory") else {
        return Ok(());
    };
    for entry in entries {
        let Some(object) = entry.as_object() else {
            continue;
        };
        let Some(raw_ids) = object.get("memberIds").and_then(Value::as_array) else {
            continue;
        };
        let member_ids: Vec<String> = raw_ids
            .iter()
            .filter_map(Value::as_str)
            .filter_map(|old| member_map.get(old))
            .cloned()
            .collect();
        let new_id = Uuid::new_v4().simple().to_string();
        sqlx::query(
            "INSERT INTO front_entries (id, system_id, member_ids, member_tiers, started_at, ended_at, note, created_at)
             VALUES ($1, $2, $3, $4,
                     COALESCE($5, now() AT TIME ZONE 'UTC'), $6, $7,
                     COALESCE($8, now() AT TIME ZONE 'UTC'))",
        )
        .bind(&new_id)
        .bind(system_id)
        .bind(serde_json::to_string(&member_ids).unwrap_or_default())
        .bind(remap_member_tiers(object.get("memberTiers"), member_map))
        .bind(timestamp_field(object, "startedAt"))
        .bind(timestamp_field(object, "endedAt"))
        .bind(optional_string(object, "note"))
        .bind(timestamp_field(object, "createdAt"))
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}

async fn import_external_links(
    connection: &mut PgConnection,
    system_id: &str,
    body: &Map<String, Value>,
    member_map: &HashMap<String, String>,
) -> Result<(), ImportError> {
    let Some(integrations) = body.get("integrations").and_then(Value::as_object) else {
        return Ok(());
    };
    let Some(links) = integrations
        .get("memberExternalLinks")
        .and_then(Value::as_array)
    else {
        return Ok(());
    };
    for entry in links {
        let Some(object) = entry.as_object() else {
            continue;
        };
        let (Some(old_member), Some(provider), Some(external_id)) = (
            object.get("memberId").and_then(Value::as_str),
            optional_string(object, "provider"),
            optional_string(object, "externalId"),
        ) else {
            continue;
        };
        let Some(member_id) = member_map.get(old_member) else {
            continue;
        };
        let new_id = Uuid::new_v4().simple().to_string();
        sqlx::query(
            "INSERT INTO member_external_links (id, system_id, member_id, provider, external_id, external_secondary_id, external_name, metadata, last_synced_at, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8,
                     COALESCE($9, now() AT TIME ZONE 'UTC'),
                     COALESCE($10, now() AT TIME ZONE 'UTC'), COALESCE($11, now() AT TIME ZONE 'UTC'))",
        )
        .bind(&new_id)
        .bind(system_id)
        .bind(member_id)
        .bind(&provider)
        .bind(&external_id)
        .bind(optional_string(object, "externalSecondaryId"))
        .bind(optional_string(object, "externalName"))
        .bind(optional_string(object, "metadata"))
        .bind(timestamp_field(object, "lastSyncedAt"))
        .bind(timestamp_field(object, "createdAt"))
        .bind(timestamp_field(object, "updatedAt"))
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}

/// Import a JSON bundle into `system_id`, mirroring `POST /api/import`:
///
/// - Formats: a bare member array, `{ members: [...] }`, or a full Solara
///   export bundle (any/no `version` — TS never gates on it; malformed JSON
///   and any other shape are refused with the TS messages).
/// - Members are de-duplicated smart/strict (in-file first, then against the
///   owner's existing members), optionally updated in place with the
///   `overrideFields` rules, or inserted under fresh generated ids owned by
///   `system_id` (the session owner — bundle ids/`systemId`s never set
///   ownership). Bundle members are inserted active in TS; here an explicit
///   truthy `isArchived` is preserved so export bundles round-trip.
/// - `frontHistory`, `notes`, `customFields` and
///   `integrations.memberExternalLinks` sections, when present, are then
///   restored with fresh ids and references remapped to the new/existing
///   member and field ids. `system` and `social` are ignored.
/// - All sections commit together. A database error rolls back the bundle.
pub async fn import_bundle(
    pool: &PgPool,
    system_id: &str,
    raw: &[u8],
) -> Result<ImportSummary, ImportError> {
    let mut transaction = pool.begin().await?;
    let summary = import_on_connection(&mut transaction, system_id, raw).await?;
    transaction.commit().await?;
    Ok(summary)
}

pub async fn import_on_connection(
    connection: &mut PgConnection,
    system_id: &str,
    raw: &[u8],
) -> Result<ImportSummary, ImportError> {
    let body: Value = serde_json::from_slice(raw).map_err(|_| ImportError::InvalidJson)?;
    let options = parse_import_options(&body);

    let (raw_members, body_object): (&[Value], Option<&Map<String, Value>>) = match &body {
        Value::Array(items) => (items, None),
        Value::Object(object) => match object.get("members").and_then(Value::as_array) {
            Some(items) => (items, Some(object)),
            None => return Err(ImportError::InvalidFormat),
        },
        _ => return Err(ImportError::InvalidFormat),
    };

    let imported_members: Vec<ImportedMember> = raw_members
        .iter()
        .filter_map(parse_imported_member)
        .collect();
    if imported_members.is_empty() {
        return Ok(ImportSummary::default());
    }

    let mut existing_full: Vec<ExistingMember> = sqlx::query_as(
        "SELECT id, name, pronouns, role, tags, description, avatar_url, color, notes
         FROM members WHERE system_id = $1 ORDER BY created_at ASC, id ASC",
    )
    .bind(system_id)
    .fetch_all(&mut *connection)
    .await?;
    let mut existing_for_dedupe: Vec<ExistingMember> = existing_full.clone();

    let mut imported_names: Vec<String> = Vec::new();
    let mut updated_names: Vec<String> = Vec::new();
    let mut skipped_names: Vec<String> = Vec::new();
    let mut duplicate_names: Vec<String> = Vec::new();
    let mut accepted: Vec<ImportedMember> = Vec::new();
    let mut member_map: HashMap<String, String> = HashMap::new();

    for member in &imported_members {
        if trim_js(&member.name).is_empty() {
            skipped_names.push(member.name.clone());
            continue;
        }
        let normalized = normalize_imported(member);
        if find_duplicate_inside_import(&normalized, &accepted, options.dedupe_mode) {
            duplicate_names.push(member.name.clone());
            skipped_names.push(member.name.clone());
            continue;
        }
        accepted.push(member.clone());

        if let Some(dedupe_index) =
            find_matching_existing(&normalized, &existing_for_dedupe, options.dedupe_mode)
        {
            duplicate_names.push(member.name.clone());
            let matched_id = existing_for_dedupe[dedupe_index].id.clone();
            remember_member_id(&mut member_map, member, &matched_id);
            if !options.update_existing_members {
                skipped_names.push(member.name.clone());
                continue;
            }
            let Some(full_index) = existing_full.iter().position(|row| row.id == matched_id) else {
                skipped_names.push(member.name.clone());
                continue;
            };
            let existing = existing_full[full_index].clone();
            let updated_name = pick_updated_value(
                &Some(existing.name.clone()),
                &Some(Some(member.name.clone())),
                options.override_fields.name,
            )
            .unwrap_or_else(|| existing.name.clone());
            let updated_pronouns = pick_updated_value(
                &existing.pronouns,
                &member.pronouns,
                options.override_fields.pronouns,
            );
            let updated_avatar_url = pick_updated_value(
                &existing.avatar_url,
                &member.avatar_url,
                options.override_fields.avatar_url,
            );
            let updated_description = pick_updated_value(
                &existing.description,
                &member.description,
                options.override_fields.description,
            );
            let updated_color = pick_updated_value(
                &existing.color,
                &member.color,
                options.override_fields.color,
            );
            let updated_role =
                pick_updated_value(&existing.role, &member.role, options.override_fields.role);
            let updated_tags = pick_updated_tags(
                &existing.tags,
                member.tags.as_ref(),
                options.override_fields.tags,
            );
            let updated_notes = pick_updated_value(
                &existing.notes,
                &member.notes,
                options.override_fields.notes,
            );

            sqlx::query(
                "UPDATE members
                 SET name = $3, pronouns = $4, avatar_url = $5, description = $6,
                     color = $7, role = $8, tags = $9, notes = $10,
                     updated_at = now() AT TIME ZONE 'UTC'
                 WHERE id = $1 AND system_id = $2",
            )
            .bind(&matched_id)
            .bind(system_id)
            .bind(&updated_name)
            .bind(&updated_pronouns)
            .bind(&updated_avatar_url)
            .bind(&updated_description)
            .bind(&updated_color)
            .bind(&updated_role)
            .bind(&updated_tags)
            .bind(&updated_notes)
            .execute(&mut *connection)
            .await?;

            updated_names.push(member.name.clone());
            existing_full[full_index] = ExistingMember {
                id: matched_id.clone(),
                name: updated_name.clone(),
                pronouns: updated_pronouns.clone(),
                role: updated_role.clone(),
                tags: updated_tags.clone(),
                description: updated_description,
                avatar_url: updated_avatar_url,
                color: updated_color,
                notes: updated_notes,
            };
            existing_for_dedupe[dedupe_index] = ExistingMember {
                id: matched_id,
                name: updated_name,
                pronouns: updated_pronouns,
                role: updated_role,
                tags: updated_tags,
                description: None,
                avatar_url: None,
                color: None,
                notes: None,
            };
            continue;
        }

        if !options.import_new_members {
            skipped_names.push(member.name.clone());
            continue;
        }

        let new_id = Uuid::new_v4().simple().to_string();
        let tags_json = insert_tags_json(member.tags.as_ref());
        sqlx::query(
            "INSERT INTO members (id, system_id, name, pronouns, avatar_url, description,
                                  color, role, tags, notes, is_archived, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11,
                     now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC')",
        )
        .bind(&new_id)
        .bind(system_id)
        .bind(&member.name)
        .bind(present_value(&member.pronouns))
        .bind(present_value(&member.avatar_url))
        .bind(present_value(&member.description))
        .bind(present_value(&member.color))
        .bind(present_value(&member.role))
        .bind(&tags_json)
        .bind(present_value(&member.notes))
        .bind(archived_value(member.is_archived.as_ref()))
        .execute(&mut *connection)
        .await?;

        imported_names.push(member.name.clone());
        remember_member_id(&mut member_map, member, &new_id);
        // TS pushes a dedupe projection keyed by a throwaway id; the row is
        // deliberately not added to the by-id map.
        existing_for_dedupe.push(ExistingMember {
            id: format!("new:{}", Uuid::new_v4().simple()),
            name: member.name.clone(),
            pronouns: present_value(&member.pronouns),
            role: present_value(&member.role),
            tags: tags_json,
            description: None,
            avatar_url: None,
            color: None,
            notes: None,
        });
    }

    if let Some(object) = body_object {
        import_dependent_sections(connection, system_id, object, &member_map).await?;
    }

    Ok(ImportSummary {
        imported: imported_names.len(),
        updated: updated_names.len(),
        skipped: skipped_names.len(),
        duplicates_detected: duplicate_names.len(),
        names: short_list(&imported_names),
        imported_names: short_list(&unique_names(&imported_names)),
        updated_names: short_list(&unique_names(&updated_names)),
        skipped_names: short_list(&unique_names(&skipped_names)),
        duplicate_names: short_list(&unique_names(&duplicate_names)),
    })
}
