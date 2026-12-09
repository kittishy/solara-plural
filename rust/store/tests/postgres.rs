use serde_json::json;
use solara_domain::notes::{Mode, normalize};
use solara_store::notes::{NotesStore, StoreError};
use sqlx::postgres::PgPoolOptions;

// Temp tables shadow any permanent tables, and disappear with this test's only
// connection. Run explicitly against a disposable PostgreSQL database.
#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn notes_lifecycle_and_ownership() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("SOLARA_TEST_DATABASE_URL")?;
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await?;
    sqlx::raw_sql(r#"
        CREATE TEMP TABLE systems (id text PRIMARY KEY, pinned_note_id text);
        CREATE TEMP TABLE members (id text PRIMARY KEY, system_id text NOT NULL REFERENCES systems(id));
        CREATE TEMP TABLE system_notes (id text PRIMARY KEY, system_id text NOT NULL REFERENCES systems(id),
            member_id text REFERENCES members(id) ON DELETE SET NULL, title text, content text NOT NULL, category text,
            is_private integer NOT NULL DEFAULT 1, created_at timestamp NOT NULL DEFAULT now(), updated_at timestamp NOT NULL DEFAULT now());
        ALTER TABLE systems ADD FOREIGN KEY (pinned_note_id) REFERENCES system_notes(id) ON DELETE SET NULL;
        INSERT INTO systems(id) VALUES ('a'), ('b');
        INSERT INTO members(id,system_id) VALUES ('ma','a'), ('mb','b');
    "#).execute(&pool).await?;
    let store = NotesStore::new(pool);
    let first = normalize(
        &json!({"title":"One","content":"Secret","memberId":"ma","isPinned":true}),
        Mode::Create,
    )?;
    let created = store.create("a", &first).await?;
    let id = created.id;
    assert_eq!(store.get("a", &id).await?.is_private, 1);
    let pinned = store.pinned("a").await?.unwrap();
    assert_eq!(
        serde_json::to_value(pinned)?,
        json!({"id":id,"title":"One"})
    );
    assert!(store.pinned("b").await?.is_none());
    assert!(matches!(
        store.get("b", &id).await,
        Err(StoreError::NotFound)
    ));
    assert!(matches!(
        store.update("b", &id, &first).await,
        Err(StoreError::InvalidMember) | Err(StoreError::NotFound)
    ));
    assert!(matches!(
        store.delete("b", &id).await,
        Err(StoreError::NotFound)
    ));
    assert!(store.list("b", 200, 0).await?.is_empty());
    let foreign = normalize(
        &json!({"content":"No","memberId":"mb","isPinned":true}),
        Mode::Create,
    )?;
    assert!(matches!(
        store.create("a", &foreign).await,
        Err(StoreError::InvalidMember)
    ));
    assert!(matches!(
        store.update("a", &id, &foreign).await,
        Err(StoreError::InvalidMember)
    ));
    assert_eq!(store.get("a", &id).await?.content, "Secret");
    assert_eq!(store.list("a", 200, 0).await?.len(), 1);
    let second = normalize(
        &json!({"content":"Two","isPrivate":false,"isPinned":true}),
        Mode::Create,
    )?;
    let id2 = store.create("a", &second).await?.id;
    let edit = normalize(&json!({"content":"Edited","isPinned":false}), Mode::Update)?;
    assert!(matches!(
        store.update("b", &id2, &edit).await,
        Err(StoreError::NotFound)
    ));
    let edited = store.update("a", &id, &edit).await?;
    assert_eq!(edited.member_id.as_deref(), Some("ma"));
    assert_eq!(store.pinned("a").await?.unwrap().id, id2);
    let clear = normalize(&json!({"content":"Edited","memberId":null}), Mode::Update)?;
    assert!(store.update("a", &id, &clear).await?.member_id.is_none());
    assert!(!store.get("a", &id).await?.is_pinned);
    assert!(store.get("a", &id2).await?.is_pinned);
    let list = store.list("a", 1, 0).await?;
    assert_eq!(list.len(), 1);
    let list_row = serde_json::to_value(&list[0])?;
    assert_eq!(list_row.as_object().unwrap().len(), 7);
    assert!(list_row["updatedAt"].as_str().unwrap().ends_with("Z"));
    store.delete("a", &id2).await?;
    assert!(store.pinned("a").await?.is_none());
    Ok(())
}
