use crate::notification_stream::{StreamNotification, publish_notification};
use serde::Serialize;
use serde_json::Value;
use solara_domain::front::{FrontFields, create_front_snapshot_signature};
use sqlx::{Executor, PgPool, Postgres, Transaction};
use std::collections::{BTreeMap, HashMap, HashSet};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("One or more memberIds are invalid")]
    InvalidMember,
    #[error("Front changed while it was being edited. Refresh and try again.")]
    Conflict,
    #[error("Front changed before it could be ended. Refresh and try again.")]
    EndConflict,
    #[error("No active front entry")]
    NotFound,
    #[error("Invalid stored front entry")]
    InvalidStoredData,
    #[error("Database request failed")]
    Database(#[from] sqlx::Error),
}

const TIERS: [&str; 5] = ["primary", "cofront", "coconscious", "background", "guest"];
const COLUMNS: &str = "id, system_id, member_ids, member_tiers";
const ISO_UTC: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";

/// Current/ended front entry with the JSON text columns parsed, mirroring
/// the TS GET/POST responses (`parseMemberIds` + `safeParseMemberTiers`).
/// The raw stored strings are kept for the DELETE response, which echoes
/// the updated row unparsed in TS.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrontEntry {
    pub id: String,
    pub system_id: String,
    pub member_ids: Vec<String>,
    pub member_tiers: BTreeMap<String, String>,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub note: Option<String>,
    pub created_at: String,
    #[serde(skip)]
    started_at_ms: i64,
    #[serde(skip)]
    raw_member_ids: String,
    #[serde(skip)]
    raw_member_tiers: Option<String>,
}

impl FrontEntry {
    /// TS `createFrontSnapshotSignature` over this entry.
    pub fn signature(&self) -> String {
        create_front_snapshot_signature(
            &self.id,
            &self.member_ids,
            Some(&self.member_tiers),
            self.note.as_deref(),
            self.started_at_ms,
        )
    }

    pub fn raw_member_ids(&self) -> &str {
        &self.raw_member_ids
    }

    pub fn raw_member_tiers(&self) -> Option<&str> {
        self.raw_member_tiers.as_deref()
    }
}

/// Outcome of a start request, distinguishing the TS shortcut responses.
#[derive(Debug)]
pub enum StartOutcome {
    /// A new entry replaced any active one (`201`).
    Created(FrontEntry),
    /// Same members, changed tiers/note: updated in place (`200`,
    /// `session_details_updated`).
    Updated(FrontEntry),
    /// Same members and session details: active entry returned as-is
    /// (`200`, `already_in_sync`).
    Unchanged(FrontEntry),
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

fn serialize_tiers(tiers: &BTreeMap<String, String>) -> String {
    serde_json::to_string(tiers).unwrap_or_default()
}

#[derive(sqlx::FromRow)]
struct FrontRow {
    id: String,
    system_id: String,
    member_ids: String,
    member_tiers: Option<String>,
    started_at: String,
    ended_at: Option<String>,
    note: Option<String>,
    created_at: String,
    started_at_ms: i64,
}

impl FrontRow {
    fn signature(&self) -> Result<String, StoreError> {
        let member_ids = parse_stored_member_ids(&self.member_ids)?;
        let tiers = safe_member_tiers(self.member_tiers.as_deref());
        Ok(create_front_snapshot_signature(
            &self.id,
            &member_ids,
            Some(&tiers),
            self.note.as_deref(),
            self.started_at_ms,
        ))
    }

    fn into_entry(self, member_ids: Vec<String>) -> FrontEntry {
        let member_tiers = safe_member_tiers(self.member_tiers.as_deref());
        FrontEntry {
            id: self.id,
            system_id: self.system_id,
            member_ids,
            member_tiers,
            started_at: self.started_at,
            ended_at: self.ended_at,
            note: self.note,
            created_at: self.created_at,
            started_at_ms: self.started_at_ms,
            raw_member_ids: self.member_ids,
            raw_member_tiers: self.member_tiers,
        }
    }

    fn into_entry_strict(self) -> Result<FrontEntry, StoreError> {
        let member_ids = parse_stored_member_ids(&self.member_ids)?;
        Ok(self.into_entry(member_ids))
    }

    /// DELETE echoes the raw row in TS, so a malformed stored value must not
    /// fail the end when no signature check needs the parsed form.
    fn into_entry_lenient(self) -> FrontEntry {
        let member_ids = parse_stored_member_ids(&self.member_ids).unwrap_or_default();
        self.into_entry(member_ids)
    }
}

const TIMESTAMP_COLUMNS: &str = "to_char(started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS started_at, \
     to_char(ended_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS ended_at, \
     note, \
     to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS created_at, \
     (floor(extract(epoch FROM started_at AT TIME ZONE 'UTC') * 1000))::bigint AS started_at_ms";

#[derive(Clone)]
pub struct FrontStore {
    pool: PgPool,
}

impl FrontStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// GET /api/front: the entry with `ended_at IS NULL`, if any.
    pub async fn current(&self, system_id: &str) -> Result<Option<FrontEntry>, StoreError> {
        let row = read_active(&self.pool, system_id).await?;
        match row {
            Some(row) => Ok(Some(row.into_entry_strict()?)),
            None => Ok(None),
        }
    }

    /// POST /api/front write path, in one transaction behind the same
    /// per-system advisory lock the TS handler takes. Member ownership is
    /// validated first (outside the transaction, and without TS's archived
    /// filter: archived members remain valid fronters).
    pub async fn start(
        &self,
        system_id: &str,
        fields: &FrontFields,
    ) -> Result<StartOutcome, StoreError> {
        let owned: Vec<String> =
            sqlx::query_scalar("SELECT id FROM members WHERE system_id = $1 AND id = ANY($2)")
                .bind(system_id)
                .bind(&fields.member_ids)
                .fetch_all(&self.pool)
                .await?;
        if owned.len() != fields.member_ids.len() {
            return Err(StoreError::InvalidMember);
        }

        let mut tx = self.pool.begin().await?;
        lock_system(&mut tx, system_id).await?;
        let active = read_active(&mut *tx, system_id).await?;

        if let Some(expected) = &fields.expected_front_id {
            let active_id = active.as_ref().map(|row| row.id.as_str());
            if active_id != expected.as_deref() {
                return Err(StoreError::Conflict);
            }
        }
        // TS computes the active signature (parsing the stored member IDs)
        // before the same-members shortcut, malformed data included.
        let active_signature = match &active {
            Some(row) => Some(row.signature()?),
            None => None,
        };
        if let Some(expected) = &fields.expected_front_signature
            && active_signature.as_deref() != expected.as_deref()
        {
            return Err(StoreError::Conflict);
        }

        if let Some(active_row) = &active {
            let active_ids = parse_stored_member_ids(&active_row.member_ids)?;
            if active_ids == fields.member_ids {
                let active_tiers = safe_member_tiers(active_row.member_tiers.as_deref());
                let tiers_changed = fields
                    .member_tiers
                    .as_ref()
                    .is_some_and(|tiers| *tiers != active_tiers);
                let note_changed = fields
                    .note
                    .as_ref()
                    .is_some_and(|note| note.as_ref() != active_row.note.as_ref());
                if tiers_changed || note_changed {
                    let resolved_tiers = fields
                        .member_tiers
                        .clone()
                        .unwrap_or_else(|| active_tiers.clone());
                    let note = fields.note.clone().flatten();
                    let row: FrontRow = sqlx::query_as(&format!(
                        "UPDATE front_entries
                         SET member_tiers = CASE WHEN $2 THEN $3 ELSE member_tiers END,
                             note = CASE WHEN $4 THEN $5 ELSE note END
                         WHERE id = $1
                         RETURNING {COLUMNS}, {TIMESTAMP_COLUMNS}"
                    ))
                    .bind(&active_row.id)
                    .bind(tiers_changed)
                    .bind(serialize_tiers(&resolved_tiers))
                    .bind(note_changed)
                    .bind(&note)
                    .fetch_one(&mut *tx)
                    .await?;
                    let entry = row.into_entry_strict()?;
                    tx.commit().await?;
                    return Ok(StartOutcome::Updated(entry));
                }
                let row = active.expect("active row checked above");
                let entry = row.into_entry_strict()?;
                tx.commit().await?;
                return Ok(StartOutcome::Unchanged(entry));
            }
        }

        sqlx::query(
            "UPDATE front_entries SET ended_at = now() AT TIME ZONE 'UTC'
             WHERE system_id = $1 AND ended_at IS NULL",
        )
        .bind(system_id)
        .execute(&mut *tx)
        .await?;

        let resolved_tiers = match &fields.member_tiers {
            Some(tiers) => tiers.clone(),
            None => match &active {
                Some(active_row) => {
                    let previous = safe_member_tiers(active_row.member_tiers.as_deref());
                    let mut carried = BTreeMap::new();
                    for member_id in &fields.member_ids {
                        if let Some(tier) = previous.get(member_id) {
                            carried.insert(member_id.clone(), tier.clone());
                        }
                    }
                    carried
                }
                None => BTreeMap::new(),
            },
        };

        let id = Uuid::new_v4().simple().to_string();
        let note = fields.note.clone().flatten();
        let row: FrontRow = sqlx::query_as(&format!(
            "INSERT INTO front_entries (id, system_id, member_ids, member_tiers, started_at, ended_at, note, created_at)
             VALUES ($1, $2, $3, $4, now() AT TIME ZONE 'UTC', NULL, $5, now() AT TIME ZONE 'UTC')
             RETURNING {COLUMNS}, {TIMESTAMP_COLUMNS}"
        ))
        .bind(&id)
        .bind(system_id)
        .bind(serde_json::to_string(&fields.member_ids).unwrap_or_default())
        .bind(serialize_tiers(&resolved_tiers))
        .bind(&note)
        .fetch_one(&mut *tx)
        .await?;
        let entry = row.into_entry_strict()?;
        tx.commit().await?;
        // Mirrors the TS `waitUntil(notifyFriendsAboutFrontChange(...started))`
        // after a successful local write: notification failures never fail
        // the front request. `notify_friends` publishes the realtime event
        // after each row insert; network push delivery remains deferred
        // to the push slice.
        let _ = notify_friends(&self.pool, system_id, &fields.member_ids, "started").await;
        Ok(StartOutcome::Created(entry))
    }

    /// DELETE /api/front: end the active entry, optionally CAS-checked
    /// against the `x-front-expected-signature` header value.
    pub async fn end(
        &self,
        system_id: &str,
        expected_signature: Option<&str>,
    ) -> Result<FrontEntry, StoreError> {
        let mut tx = self.pool.begin().await?;
        lock_system(&mut tx, system_id).await?;
        let active = read_active(&mut *tx, system_id)
            .await?
            .ok_or(StoreError::NotFound)?;
        if let Some(expected) = expected_signature
            && active.signature()? != expected
        {
            return Err(StoreError::EndConflict);
        }
        let row: FrontRow = sqlx::query_as(&format!(
            "UPDATE front_entries SET ended_at = now() AT TIME ZONE 'UTC'
             WHERE id = $1
             RETURNING {COLUMNS}, {TIMESTAMP_COLUMNS}"
        ))
        .bind(&active.id)
        .fetch_one(&mut *tx)
        .await?;
        let entry = row.into_entry_lenient();
        tx.commit().await?;
        // TS `waitUntil(notifyFriendsAboutFrontChange(...ended))` — same
        // best-effort contract as the started path above.
        let _ = notify_friends(&self.pool, system_id, &[], "ended").await;
        Ok(entry)
    }
}

async fn lock_system(
    tx: &mut Transaction<'_, Postgres>,
    system_id: &str,
) -> Result<(), StoreError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(system_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn read_active<'a>(
    db: impl Executor<'a, Database = Postgres>,
    system_id: &str,
) -> Result<Option<FrontRow>, StoreError> {
    let row: Option<FrontRow> = sqlx::query_as(&format!(
        "SELECT {COLUMNS}, {TIMESTAMP_COLUMNS}
         FROM front_entries WHERE system_id = $1 AND ended_at IS NULL
         ORDER BY started_at DESC, id ASC LIMIT 1"
    ))
    .bind(system_id)
    .fetch_optional(db)
    .await?;
    Ok(row)
}

/// Mirror TS `notifyFriendsAboutFrontChange` + `createNotification`: one
/// `friend_front_changed` row per friend system, naming only the fronting
/// members that friend may see (a share row whose visibility is not
/// `'hidden'`), published to the realtime broker right after its insert
/// commits (each insert here is auto-committed). Network push delivery is
/// out of scope (deferred to the push slice). Callers swallow any error,
/// matching the TS `waitUntil(...).catch(...)` contract.
async fn notify_friends(
    pool: &PgPool,
    system_id: &str,
    member_ids: &[String],
    event: &str,
) -> Result<(), StoreError> {
    let friendships: Vec<(String, String)> = sqlx::query_as(
        "SELECT system_a_id, system_b_id FROM system_friendships
         WHERE system_a_id = $1 OR system_b_id = $1",
    )
    .bind(system_id)
    .fetch_all(pool)
    .await?;
    if friendships.is_empty() {
        return Ok(());
    }
    let friend_ids: Vec<String> = friendships
        .iter()
        .map(|(a, b)| if a == system_id { b.clone() } else { a.clone() })
        .collect();

    let owner_name: Option<String> = sqlx::query_scalar("SELECT name FROM systems WHERE id = $1")
        .bind(system_id)
        .fetch_optional(pool)
        .await?;
    let owner_name = owner_name.as_deref().unwrap_or("A friend");

    let shares: Vec<(String, String)> = sqlx::query_as(
        "SELECT friend_system_id, member_id FROM system_friend_member_shares
         WHERE owner_system_id = $1 AND friend_system_id = ANY($2)
           AND visibility IS DISTINCT FROM 'hidden'",
    )
    .bind(system_id)
    .bind(&friend_ids)
    .fetch_all(pool)
    .await?;
    let mut visible_by_friend: HashMap<String, HashSet<String>> = HashMap::new();
    for (friend_id, member_id) in shares {
        visible_by_friend
            .entry(friend_id)
            .or_default()
            .insert(member_id);
    }

    let member_names: HashMap<String, String> = if member_ids.is_empty() {
        HashMap::new()
    } else {
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT id, name FROM members WHERE system_id = $1 AND id = ANY($2)")
                .bind(system_id)
                .bind(member_ids)
                .fetch_all(pool)
                .await?;
        rows.into_iter()
            .filter(|(_, name)| !name.is_empty())
            .collect()
    };

    for friend_id in &friend_ids {
        let visible = visible_by_friend.get(friend_id);
        let visible_names: Vec<&str> = member_ids
            .iter()
            .filter(|member_id| visible.is_some_and(|set| set.contains(member_id.as_str())))
            .filter_map(|member_id| member_names.get(member_id).map(String::as_str))
            .collect();

        let (title, body) = if event == "ended" {
            (
                format!("{owner_name} ended their front"),
                "They are not listing anyone in front right now.".to_owned(),
            )
        } else if visible_names.is_empty() {
            (
                format!("{owner_name} updated their front"),
                "Their front changed.".to_owned(),
            )
        } else {
            (
                format!("{owner_name} updated their front"),
                format!(
                    "{} {} in front.",
                    visible_names.join(", "),
                    if visible_names.len() == 1 {
                        "is"
                    } else {
                        "are"
                    }
                ),
            )
        };

        // TS stores `JSON.stringify(data)` with keys in this order.
        let data = format!(
            "{{\"ownerSystemId\":{},\"event\":{},\"visibleFrontCount\":{}}}",
            serde_json::to_string(system_id).unwrap_or_default(),
            serde_json::to_string(event).unwrap_or_default(),
            visible_names.len(),
        );
        let id = Uuid::new_v4().simple().to_string();
        let created_at: String = sqlx::query_scalar(&format!(
            "INSERT INTO notifications (id, recipient_system_id, actor_system_id, type, title, body, data, read_at, created_at)
             VALUES ($1, $2, $3, 'friend_front_changed', $4, $5, $6, NULL, now() AT TIME ZONE 'UTC')
             RETURNING to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC})"
        ))
        .bind(&id)
        .bind(friend_id)
        .bind(system_id)
        .bind(&title)
        .bind(&body)
        .bind(&data)
        .fetch_one(pool)
        .await?;
        // TS `createNotification` publishes the emit-time snapshot right
        // after the insert; fire-and-forget, so it can never fail this
        // already-swallowing best-effort fan-out.
        publish_notification(
            friend_id,
            StreamNotification {
                id,
                notification_type: "friend_front_changed".to_owned(),
                title,
                body,
                created_at,
            },
        );
    }
    Ok(())
}
