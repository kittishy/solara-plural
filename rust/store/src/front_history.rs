use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use std::collections::BTreeMap;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("One or more memberIds are invalid")]
    InvalidMember,
    #[error("Front entry not found")]
    NotFound,
    #[error("Invalid stored front entry")]
    InvalidStoredData,
    #[error("Database request failed")]
    Database(#[from] sqlx::Error),
}

const TIERS: [&str; 5] = ["primary", "cofront", "coconscious", "background", "guest"];
const COLUMNS: &str = "id, system_id, member_ids, member_tiers";
const TIMESTAMP_COLUMNS: &str = "to_char(started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS started_at, \
     to_char(ended_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS ended_at, \
     note, \
     to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS created_at";

/// Validated retroactive-entry fields, mirroring the TS POST/PUT body
/// handling in `app/api/front/history` (member ownership is checked here;
/// the note/date/tier validation lives in the HTTP handler, in TS order).
#[derive(Debug)]
pub struct HistoryFields {
    pub member_ids: Vec<String>,
    pub member_tiers: BTreeMap<String, String>,
    pub started_at: NaiveDateTime,
    pub ended_at: NaiveDateTime,
    pub note: Option<String>,
}

/// Ended front entry with the JSON text columns parsed, mirroring the TS
/// GET/POST/PUT responses (`parseMemberIds` + `safeParseMemberTiers`).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrontHistoryEntry {
    pub id: String,
    pub system_id: String,
    pub member_ids: Vec<String>,
    pub member_tiers: BTreeMap<String, String>,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub note: Option<String>,
    pub created_at: String,
}

/// Mirror TS `parseDatetimeLocalValue` (`new Date(value)`, null on NaN):
/// ISO strings with `Z`/offset are converted to UTC, naive datetime-local
/// values are taken as UTC (the server zone in TS deployments), and a bare
/// date is UTC midnight. Anything unparseable is `None`.
pub fn parse_datetime_local_value(value: &str) -> Option<NaiveDateTime> {
    let text = solara_domain::trim_js(value);
    if text.is_empty() {
        return None;
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(text) {
        return Some(parsed.with_timezone(&Utc).naive_utc());
    }
    for format in [
        "%Y-%m-%dT%H:%M:%S%.f%:z",
        "%Y-%m-%dT%H:%M:%S%:z",
        "%Y-%m-%dT%H:%M%:z",
        "%Y-%m-%dT%H:%M:%S%.f%z",
        "%Y-%m-%dT%H:%M:%S%z",
        "%Y-%m-%dT%H:%M%z",
    ] {
        if let Ok(parsed) = DateTime::parse_from_str(text, format) {
            return Some(parsed.with_timezone(&Utc).naive_utc());
        }
    }
    for format in [
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
    ] {
        if let Ok(parsed) = NaiveDateTime::parse_from_str(text, format) {
            return Some(parsed);
        }
    }
    for format in ["%Y-%m-%d", "%Y-%m", "%Y"] {
        if let Ok(parsed) = NaiveDate::parse_from_str(text, format) {
            return parsed.and_hms_opt(0, 0, 0);
        }
    }
    None
}

/// Mirror TS `parseMemberIds`: JSON array of strings, anything else throws.
fn parse_stored_member_ids(raw: &str) -> Result<Vec<String>, StoreError> {
    let parsed: Value = serde_json::from_str(raw).map_err(|_| StoreError::InvalidStoredData)?;
    let items = parsed.as_array().ok_or(StoreError::InvalidStoredData)?;
    let mut ids = Vec::with_capacity(items.len());
    for item in items {
        ids.push(
            item.as_str()
                .ok_or(StoreError::InvalidStoredData)?
                .to_owned(),
        );
    }
    Ok(ids)
}

/// Mirror TS `safeParseMemberTiers`: any malformed stored value yields `{}`.
fn safe_member_tiers(raw: Option<&str>) -> BTreeMap<String, String> {
    let Some(raw) = raw.filter(|value| !value.is_empty()) else {
        return BTreeMap::new();
    };
    let Ok(parsed) = serde_json::from_str::<Value>(raw) else {
        return BTreeMap::new();
    };
    let Some(object) = parsed.as_object() else {
        return BTreeMap::new();
    };
    let mut tiers = BTreeMap::new();
    for (member_id, tier) in object {
        let Some(tier) = tier.as_str().filter(|role| TIERS.contains(role)) else {
            return BTreeMap::new();
        };
        tiers.insert(member_id.clone(), tier.to_owned());
    }
    tiers
}

#[derive(sqlx::FromRow)]
struct FrontHistoryRow {
    id: String,
    system_id: String,
    member_ids: String,
    member_tiers: Option<String>,
    started_at: String,
    ended_at: Option<String>,
    note: Option<String>,
    created_at: String,
}

impl FrontHistoryRow {
    fn into_entry(self, member_ids: Vec<String>) -> FrontHistoryEntry {
        FrontHistoryEntry {
            id: self.id,
            system_id: self.system_id,
            member_ids,
            member_tiers: safe_member_tiers(self.member_tiers.as_deref()),
            started_at: self.started_at,
            ended_at: self.ended_at,
            note: self.note,
            created_at: self.created_at,
        }
    }

    fn into_entry_strict(self) -> Result<FrontHistoryEntry, StoreError> {
        let member_ids = parse_stored_member_ids(&self.member_ids)?;
        Ok(self.into_entry(member_ids))
    }
}

#[derive(Clone)]
pub struct FrontHistoryStore {
    pool: PgPool,
}

impl FrontHistoryStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// GET /api/front/history: this system's ended entries, newest
    /// `started_at` first, paginated. TS orders by `startedAt` desc only;
    /// `id ASC` is a deterministic tiebreak for equal starts.
    pub async fn list(
        &self,
        system_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<FrontHistoryEntry>, StoreError> {
        let rows: Vec<FrontHistoryRow> = sqlx::query_as(&format!(
            "SELECT {COLUMNS}, {TIMESTAMP_COLUMNS}
             FROM front_entries
             WHERE system_id = $1 AND ended_at IS NOT NULL
             ORDER BY started_at DESC, id ASC LIMIT $2 OFFSET $3"
        ))
        .bind(system_id)
        .bind(limit)
        .bind(offset.max(0))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(FrontHistoryRow::into_entry_strict)
            .collect()
    }

    /// Whether an entry with this id belongs to the system. The PUT handler
    /// checks this before parsing the body, matching TS, which returns
    /// `404 Front entry not found` ahead of any body validation.
    pub async fn exists(&self, system_id: &str, id: &str) -> Result<bool, StoreError> {
        let found: Option<String> =
            sqlx::query_scalar("SELECT id FROM front_entries WHERE system_id = $1 AND id = $2")
                .bind(system_id)
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        Ok(found.is_some())
    }

    /// Mirror the TS member-ownership check: every `memberIds` entry must
    /// be a member of the session system. The distinct-row count comparison
    /// also rejects duplicated ids, exactly like the TS `inArray` length
    /// check. The HTTP handler calls this between the date checks and the
    /// tier validation, in TS order; `create`/`update` re-check so direct
    /// store callers keep the same guarantee.
    pub async fn validate_members(
        &self,
        system_id: &str,
        member_ids: &[String],
    ) -> Result<(), StoreError> {
        if member_ids.is_empty() {
            return Err(StoreError::InvalidMember);
        }
        let owned: Vec<String> =
            sqlx::query_scalar("SELECT id FROM members WHERE system_id = $1 AND id = ANY($2)")
                .bind(system_id)
                .bind(member_ids)
                .fetch_all(&self.pool)
                .await?;
        if owned.len() != member_ids.len() {
            return Err(StoreError::InvalidMember);
        }
        Ok(())
    }

    /// POST /api/front/history: insert a retroactive ended entry.
    pub async fn create(
        &self,
        system_id: &str,
        fields: &HistoryFields,
    ) -> Result<FrontHistoryEntry, StoreError> {
        self.validate_members(system_id, &fields.member_ids).await?;
        let id = Uuid::new_v4().simple().to_string();
        let row: FrontHistoryRow = sqlx::query_as(&format!(
            "INSERT INTO front_entries (id, system_id, member_ids, member_tiers, started_at, ended_at, note, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, now() AT TIME ZONE 'UTC')
             RETURNING {COLUMNS}, {TIMESTAMP_COLUMNS}"
        ))
        .bind(&id)
        .bind(system_id)
        .bind(serde_json::to_string(&fields.member_ids).unwrap_or_default())
        .bind(serde_json::to_string(&fields.member_tiers).unwrap_or_default())
        .bind(fields.started_at)
        .bind(fields.ended_at)
        .bind(&fields.note)
        .fetch_one(&self.pool)
        .await?;
        row.into_entry_strict()
    }

    /// PUT /api/front/history/{id}: full-field replace of one of this
    /// system's entries (ended or active). A foreign or missing id is
    /// `NotFound`, checked before member ownership, as in TS.
    pub async fn update(
        &self,
        system_id: &str,
        id: &str,
        fields: &HistoryFields,
    ) -> Result<FrontHistoryEntry, StoreError> {
        if !self.exists(system_id, id).await? {
            return Err(StoreError::NotFound);
        }
        self.validate_members(system_id, &fields.member_ids).await?;
        let row: FrontHistoryRow = sqlx::query_as(&format!(
            "UPDATE front_entries
             SET member_ids = $3, member_tiers = $4, started_at = $5, ended_at = $6, note = $7
             WHERE id = $1 AND system_id = $2
             RETURNING {COLUMNS}, {TIMESTAMP_COLUMNS}"
        ))
        .bind(id)
        .bind(system_id)
        .bind(serde_json::to_string(&fields.member_ids).unwrap_or_default())
        .bind(serde_json::to_string(&fields.member_tiers).unwrap_or_default())
        .bind(fields.started_at)
        .bind(fields.ended_at)
        .bind(&fields.note)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(StoreError::NotFound)?;
        row.into_entry_strict()
    }
}
