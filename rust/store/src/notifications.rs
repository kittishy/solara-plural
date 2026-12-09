use serde::Serialize;
use serde_json::Value;
use sqlx::{FromRow, PgPool};
use std::collections::{HashMap, HashSet};

/// Mirror `parseLimit`: JS `parseInt` semantics (leading whitespace and an
/// optional sign, then digits), default 30 when there are no digits or the
/// value is not finite, clamped to 1..=80.
pub fn parse_limit(value: Option<&str>) -> i64 {
    let Some(raw) = value else {
        return 30;
    };
    let text = raw.trim_start_matches(|c: char| c == '\u{feff}' || c.is_whitespace());
    let (negative, digits_text) = if let Some(rest) = text.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = text.strip_prefix('+') {
        (false, rest)
    } else {
        (false, text)
    };
    let digits: String = digits_text
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return 30;
    }
    let Ok(magnitude) = digits.parse::<f64>() else {
        return 30;
    };
    let parsed = if negative { -magnitude } else { magnitude };
    if !parsed.is_finite() {
        30
    } else if parsed < 1.0 {
        1
    } else if parsed > 80.0 {
        80
    } else {
        parsed as i64
    }
}

/// Mirror `parseData`: empty or unparseable stored JSON, and JSON that is
/// not a plain object, all become `None`.
pub fn parse_data(value: Option<&str>) -> Option<Value> {
    let raw = value.filter(|text| !text.is_empty())?;
    let parsed = serde_json::from_str::<Value>(raw).ok()?;
    parsed.is_object().then_some(parsed)
}

/// Response row mirroring the TS schema row in schema order. In `list`
/// results, `friend_front_changed` rows are enriched at read time with the
/// actor's current front (see `enrich_friend_front_rows`); `data` otherwise
/// stays the raw stored text for the GET handler to run through
/// `parse_data`, while PATCH returns the row as-is, exactly like the TS
/// handlers.
#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    pub id: String,
    pub recipient_system_id: String,
    pub actor_system_id: Option<String>,
    #[serde(rename = "type")]
    #[sqlx(rename = "type")]
    pub notification_type: String,
    pub title: String,
    pub body: String,
    pub data: Option<String>,
    pub read_at: Option<String>,
    pub created_at: String,
}

const ISO_UTC: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";
const COLUMNS: &str = "id, recipient_system_id, actor_system_id, type, title, body, data";

pub async fn list(
    pool: &PgPool,
    owner: &str,
    limit: i64,
    unread_only: bool,
) -> Result<Vec<Notification>, sqlx::Error> {
    let limit = limit.clamp(1, 80);
    let mut rows: Vec<Notification> = sqlx::query_as(&format!(
        "SELECT {COLUMNS},
                to_char(read_at AT TIME ZONE 'UTC', {ISO_UTC}) AS read_at,
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at
         FROM notifications
         WHERE recipient_system_id = $1 AND ($3 = false OR read_at IS NULL)
         ORDER BY created_at DESC, id ASC LIMIT $2"
    ))
    .bind(owner)
    .bind(limit)
    .bind(unread_only)
    .fetch_all(pool)
    .await?;
    enrich_friend_front_rows(pool, owner, &mut rows).await?;
    Ok(rows)
}

pub async fn unread_count(pool: &PgPool, owner: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE recipient_system_id = $1 AND read_at IS NULL",
    )
    .bind(owner)
    .fetch_one(pool)
    .await
}

pub async fn set_read(
    pool: &PgPool,
    owner: &str,
    id: &str,
    read: bool,
) -> Result<Option<Notification>, sqlx::Error> {
    sqlx::query_as(&format!(
        "UPDATE notifications
         SET read_at = CASE WHEN $3 THEN now() AT TIME ZONE 'UTC' ELSE NULL END
         WHERE recipient_system_id = $1 AND id = $2
         RETURNING {COLUMNS},
                   to_char(read_at AT TIME ZONE 'UTC', {ISO_UTC}) AS read_at,
                   to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at"
    ))
    .bind(owner)
    .bind(id)
    .bind(read)
    .fetch_optional(pool)
    .await
}

pub async fn mark_all_read(pool: &PgPool, owner: &str) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE notifications SET read_at = now() AT TIME ZONE 'UTC'
         WHERE recipient_system_id = $1 AND read_at IS NULL",
    )
    .bind(owner)
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

/// The live front of one notification actor, as visible to one recipient.
struct LiveFront {
    owner_name: String,
    active: bool,
    visible_names: Vec<String>,
}

fn front_owner_id(row: &Notification) -> Option<String> {
    if let Some(actor) = &row.actor_system_id {
        return Some(actor.clone());
    }
    parse_data(row.data.as_deref())?
        .get("ownerSystemId")?
        .as_str()
        .map(str::to_owned)
}

/// Present each `friend_front_changed` row with the actor's CURRENT front
/// instead of the snapshot stored at event time, so stacked change
/// notifications all describe who is in front right now. Title/body reuse
/// the strings from `lib/notifications/front-change.ts`, and
/// `data.visibleFrontCount` is recomputed to the live visible count when
/// that key is present in the stored data. Every other row — and PATCH /
/// read-all, which never pass through here — is untouched.
///
/// DELIBERATE DIVERGENCE from TS (user-requested 2026-12-09, recorded in
/// docs/rust/HANDOFF.md and PARITY.md): the stored snapshot copied from
/// `front-change.ts` confused users about who is in front *now*. Do not
/// "fix" this back to stored title/body — the read-time recomputation below
/// is the intended behavior; the event-time snapshot remains only in the
/// stored row (and in push, when that slice lands).
async fn enrich_friend_front_rows(
    pool: &PgPool,
    recipient: &str,
    rows: &mut [Notification],
) -> Result<(), sqlx::Error> {
    let mut owner_ids: Vec<String> = Vec::new();
    for row in rows.iter() {
        if row.notification_type == "friend_front_changed"
            && let Some(owner_id) = front_owner_id(row)
            && !owner_ids.contains(&owner_id)
        {
            owner_ids.push(owner_id);
        }
    }
    if owner_ids.is_empty() {
        return Ok(());
    }

    let mut live_by_owner: HashMap<String, LiveFront> = HashMap::new();
    for owner_id in &owner_ids {
        let live = live_front(pool, recipient, owner_id).await?;
        live_by_owner.insert(owner_id.clone(), live);
    }

    for row in rows.iter_mut() {
        if row.notification_type != "friend_front_changed" {
            continue;
        }
        let Some(owner_id) = front_owner_id(row) else {
            continue;
        };
        let Some(live) = live_by_owner.get(&owner_id) else {
            continue;
        };

        row.title = if live.active {
            format!("{} updated their front", live.owner_name)
        } else {
            format!("{} ended their front", live.owner_name)
        };
        row.body = if !live.active {
            "They are not listing anyone in front right now.".to_owned()
        } else if live.visible_names.is_empty() {
            "Their front changed.".to_owned()
        } else {
            format!(
                "{} {} in front.",
                live.visible_names.join(", "),
                if live.visible_names.len() == 1 {
                    "is"
                } else {
                    "are"
                }
            )
        };

        if let Some(mut data) = parse_data(row.data.as_deref())
            && let Some(object) = data.as_object_mut()
            && object.contains_key("visibleFrontCount")
        {
            object.insert(
                "visibleFrontCount".to_owned(),
                Value::from(live.visible_names.len() as u64),
            );
            row.data = Some(serde_json::to_string(&data).unwrap_or_default());
        }
    }
    Ok(())
}

async fn live_front(
    pool: &PgPool,
    recipient: &str,
    owner_id: &str,
) -> Result<LiveFront, sqlx::Error> {
    // TS: `owner?.name ?? 'A friend'`.
    let owner_name: Option<String> = sqlx::query_scalar("SELECT name FROM systems WHERE id = $1")
        .bind(owner_id)
        .fetch_optional(pool)
        .await?;
    let owner_name = owner_name.unwrap_or_else(|| "A friend".to_owned());

    let active_member_ids: Option<String> = sqlx::query_scalar(
        "SELECT member_ids FROM front_entries
         WHERE system_id = $1 AND ended_at IS NULL
         ORDER BY started_at DESC, id DESC LIMIT 1",
    )
    .bind(owner_id)
    .fetch_optional(pool)
    .await?;
    let Some(raw_member_ids) = active_member_ids else {
        return Ok(LiveFront {
            owner_name,
            active: false,
            visible_names: Vec::new(),
        });
    };

    let member_ids: Vec<String> = match serde_json::from_str::<Value>(&raw_member_ids) {
        Ok(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    };
    if member_ids.is_empty() {
        return Ok(LiveFront {
            owner_name,
            active: true,
            visible_names: Vec::new(),
        });
    }

    // Mirror front-change.ts: shares for (owner, recipient) whose
    // visibility is not 'hidden' make that member visible to this recipient.
    let visible: Vec<String> = sqlx::query_scalar(
        "SELECT member_id FROM system_friend_member_shares
         WHERE owner_system_id = $1 AND friend_system_id = $2 AND visibility <> 'hidden'",
    )
    .bind(owner_id)
    .bind(recipient)
    .fetch_all(pool)
    .await?;
    let visible_set: HashSet<&str> = visible.iter().map(String::as_str).collect();

    let member_rows: Vec<(String, String)> =
        sqlx::query_as("SELECT id, name FROM members WHERE system_id = $1 AND id = ANY($2)")
            .bind(owner_id)
            .bind(&member_ids)
            .fetch_all(pool)
            .await?;
    let name_by_id: HashMap<&str, &str> = member_rows
        .iter()
        .map(|(id, name)| (id.as_str(), name.as_str()))
        .collect();

    // Live-front order, visible members only; an empty name drops out,
    // mirroring the TS `.filter((name): name is string => Boolean(name))`.
    let visible_names = member_ids
        .iter()
        .filter(|id| visible_set.contains(id.as_str()))
        .filter_map(|id| name_by_id.get(id.as_str()))
        .filter(|name| !name.is_empty())
        .map(|name| (*name).to_owned())
        .collect();

    Ok(LiveFront {
        owner_name,
        active: true,
        visible_names,
    })
}
