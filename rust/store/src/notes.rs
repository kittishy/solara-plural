use chrono::{NaiveDateTime, SecondsFormat};
use serde::{Serialize, Serializer};
use solara_domain::notes::NoteFields;
use sqlx::{Executor, FromRow, PgPool, Postgres, Transaction};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("Note not found")]
    NotFound,
    #[error("memberId does not belong to this system")]
    InvalidMember,
    #[error("Database request failed")]
    Database(#[from] sqlx::Error),
}

fn iso_timestamp<S: Serializer>(
    timestamp: &NaiveDateTime,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(
        &timestamp
            .and_utc()
            .to_rfc3339_opts(SecondsFormat::Millis, true),
    )
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    pub system_id: String,
    pub member_id: Option<String>,
    pub title: Option<String>,
    pub content: String,
    pub category: Option<String>,
    pub is_private: i32,
    #[serde(serialize_with = "iso_timestamp")]
    pub created_at: NaiveDateTime,
    #[serde(serialize_with = "iso_timestamp")]
    pub updated_at: NaiveDateTime,
    pub is_pinned: bool,
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ListNote {
    pub id: String,
    pub title: Option<String>,
    pub content: String,
    pub member_id: Option<String>,
    pub category: Option<String>,
    pub is_private: i32,
    #[serde(serialize_with = "iso_timestamp")]
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Serialize, FromRow)]
pub struct PinnedNote {
    pub id: String,
    pub title: Option<String>,
}

#[derive(Clone)]
pub struct NotesStore {
    pool: PgPool,
}

impl NotesStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn list(
        &self,
        system_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ListNote>, StoreError> {
        let limit = if limit == 0 { 200 } else { limit.clamp(1, 500) };
        Ok(sqlx::query_as(
            "SELECT id, title, content, member_id, category, is_private, updated_at
             FROM system_notes WHERE system_id = $1 ORDER BY updated_at DESC, id ASC LIMIT $2 OFFSET $3",
        ).bind(system_id).bind(limit).bind(offset.max(0)).fetch_all(&self.pool).await?)
    }

    pub async fn get(&self, system_id: &str, id: &str) -> Result<Note, StoreError> {
        read_note(&self.pool, system_id, id).await
    }

    pub async fn pinned(&self, system_id: &str) -> Result<Option<PinnedNote>, StoreError> {
        Ok(sqlx::query_as(
            "SELECT n.id, n.title FROM systems s JOIN system_notes n
               ON n.system_id = s.id AND n.id = s.pinned_note_id WHERE s.id = $1",
        )
        .bind(system_id)
        .fetch_optional(&self.pool)
        .await?)
    }

    pub async fn create(&self, system_id: &str, fields: &NoteFields) -> Result<Note, StoreError> {
        let mut tx = self.pool.begin().await?;
        let member_id = fields
            .member_id
            .as_ref()
            .and_then(|member| member.as_deref());
        check_member(&mut tx, system_id, member_id).await?;
        let id = Uuid::new_v4().simple().to_string();
        sqlx::query(
            "INSERT INTO system_notes (id, system_id, member_id, title, content, category, is_private, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, now() AT TIME ZONE 'UTC', now() AT TIME ZONE 'UTC')",
        ).bind(&id).bind(system_id).bind(member_id).bind(&fields.title).bind(&fields.content)
         .bind(&fields.category).bind(i32::from(fields.is_private.unwrap_or(true))).execute(&mut *tx).await?;
        if fields.is_pinned == Some(true) {
            set_pin(&mut tx, system_id, &id, true).await?;
        }
        let note = read_note(&mut *tx, system_id, &id).await?;
        tx.commit().await?;
        Ok(note)
    }

    pub async fn update(
        &self,
        system_id: &str,
        id: &str,
        fields: &NoteFields,
    ) -> Result<Note, StoreError> {
        let mut tx = self.pool.begin().await?;
        let member_id = fields
            .member_id
            .as_ref()
            .and_then(|member| member.as_deref());
        check_member(&mut tx, system_id, member_id).await?;
        let changed = sqlx::query(
            "UPDATE system_notes SET title = $3, content = $4, category = $5,
               member_id = CASE WHEN $6 THEN $7 ELSE member_id END,
               is_private = COALESCE($8, is_private), updated_at = now() AT TIME ZONE 'UTC'
             WHERE system_id = $1 AND id = $2",
        )
        .bind(system_id)
        .bind(id)
        .bind(&fields.title)
        .bind(&fields.content)
        .bind(&fields.category)
        .bind(fields.member_id.is_some())
        .bind(member_id)
        .bind(fields.is_private.map(i32::from))
        .execute(&mut *tx)
        .await?;
        if changed.rows_affected() == 0 {
            return Err(StoreError::NotFound);
        }
        if let Some(pinned) = fields.is_pinned {
            set_pin(&mut tx, system_id, id, pinned).await?;
        }
        let note = read_note(&mut *tx, system_id, id).await?;
        tx.commit().await?;
        Ok(note)
    }

    pub async fn delete(&self, system_id: &str, id: &str) -> Result<(), StoreError> {
        // The production FK clears systems.pinned_note_id atomically on deletion.
        let result = sqlx::query("DELETE FROM system_notes WHERE system_id = $1 AND id = $2")
            .bind(system_id)
            .bind(id)
            .execute(&self.pool)
            .await?;
        if result.rows_affected() == 0 {
            return Err(StoreError::NotFound);
        }
        Ok(())
    }
}

async fn read_note<'a>(
    db: impl Executor<'a, Database = Postgres>,
    system_id: &str,
    id: &str,
) -> Result<Note, StoreError> {
    sqlx::query_as(
        "SELECT n.id, n.system_id, n.member_id, n.title, n.content, n.category, n.is_private,
            n.created_at, n.updated_at, (s.pinned_note_id IS NOT DISTINCT FROM n.id) AS is_pinned
         FROM system_notes n JOIN systems s ON s.id = n.system_id WHERE n.system_id = $1 AND n.id = $2",
    ).bind(system_id).bind(id).fetch_optional(db).await?.ok_or(StoreError::NotFound)
}

async fn check_member(
    tx: &mut Transaction<'_, Postgres>,
    system_id: &str,
    member_id: Option<&str>,
) -> Result<(), StoreError> {
    if let Some(member_id) = member_id {
        let owned: Option<String> =
            sqlx::query_scalar("SELECT id FROM members WHERE system_id = $1 AND id = $2 FOR SHARE")
                .bind(system_id)
                .bind(member_id)
                .fetch_optional(&mut **tx)
                .await?;
        if owned.is_none() {
            return Err(StoreError::InvalidMember);
        }
    }
    Ok(())
}

async fn set_pin(
    tx: &mut Transaction<'_, Postgres>,
    system_id: &str,
    id: &str,
    pinned: bool,
) -> Result<(), StoreError> {
    // A stale unpin mutates only its own note. A subsequent pin wins atomically.
    sqlx::query(
        "UPDATE systems SET pinned_note_id = CASE WHEN $3 THEN $2 ELSE NULL END
                 WHERE id = $1 AND ($3 OR pinned_note_id = $2)",
    )
    .bind(system_id)
    .bind(id)
    .bind(pinned)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
