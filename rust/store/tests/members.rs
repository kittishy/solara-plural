use serde_json::{Map, json};
use solara_store::members::{NewMember, create, list, save_custom_values};
use sqlx::postgres::PgPoolOptions;

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn active_members_are_paginated_within_the_session_owner()
-> Result<(), Box<dyn std::error::Error>> {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("SOLARA_TEST_DATABASE_URL")?)
        .await?;
    sqlx::raw_sql(
        r#"
        CREATE TEMP TABLE members (id text primary key, name text, system_id text, is_archived int,
            pronouns text, role text, tags text, color text, avatar_url text);
        INSERT INTO members(id,name,system_id,is_archived,tags)
        SELECT lpad(i::text,4,'0'), 'Same name', 'owner', 0, '["old",null]'
        FROM generate_series(1,501) i;
        INSERT INTO members(id,name,system_id,is_archived)
        VALUES ('archived','Archived','owner',1), ('foreign','Other','other',0);
    "#,
    )
    .execute(&pool)
    .await?;
    let first = list(&pool, "owner", 500, 0).await?;
    assert_eq!((first.data.len(), first.total), (500, 501));
    let last = serde_json::to_value(list(&pool, "owner", 500, 500).await?)?;
    assert_eq!(
        last,
        json!({"total":501,"data":[{"id":"0501","name":"Same name","tags":["old"],
        "pronouns":null,"role":null,"color":null,"avatarUrl":null}]})
    );
    assert!(list(&pool, "owner", 500, 501).await?.data.is_empty());
    assert_eq!(list(&pool, "other", 500, 0).await?.total, 1);
    assert_eq!(list(&pool, "missing", 500, 0).await?.total, 0);
    Ok(())
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn created_member_and_custom_values_stay_within_the_owner()
-> Result<(), Box<dyn std::error::Error>> {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("SOLARA_TEST_DATABASE_URL")?)
        .await?;
    sqlx::raw_sql(
        r#"
        CREATE TEMP TABLE members (id text primary key, system_id text, name text, pronouns text,
            avatar_url text, description text, color text, role text, tags text, notes text,
            is_archived int, created_at timestamp, updated_at timestamp);
        CREATE TEMP TABLE custom_fields (id text primary key, system_id text, type text, options text);
        CREATE TEMP TABLE member_field_values (id text primary key, system_id text, member_id text,
            field_id text, value text, created_at timestamp, updated_at timestamp,
            UNIQUE (member_id, field_id));
        INSERT INTO custom_fields VALUES
            ('f-text', 'owner', 'text', NULL),
            ('f-choice', 'owner', 'select', '[{"label":"First Choice"},{"label":"Second"}]'),
            ('f-flag', 'owner', 'checkbox', NULL),
            ('f-foreign', 'other', 'text', NULL);
    "#,
    )
    .execute(&pool)
    .await?;

    let member = create(
        &pool,
        "owner",
        &NewMember {
            name: "Júlia".into(),
            pronouns: Some("ela/dela".into()),
            avatar_url: None,
            description: None,
            color: None,
            role: None,
            tags_json: Some(r#"["a","b"]"#.into()),
            notes: None,
        },
    )
    .await?;
    assert_eq!(member.is_archived, 0);
    assert!(member.created_at.ends_with('Z'));

    let raw: Map<String, serde_json::Value> = json!({
        "f-text": "  hello  ",
        "f-choice": "second",
        "f-flag": false,
        "f-foreign": "nope",
        "unknown-field": "ignored",
    })
    .as_object()
    .unwrap()
    .clone();
    let saved = save_custom_values(&pool, "owner", &member.id, Some(&raw)).await?;
    assert_eq!(
        saved,
        vec![
            ("f-text".to_string(), "hello".to_string()),
            ("f-choice".to_string(), "second".to_string()),
            ("f-flag".to_string(), "false".to_string()),
        ]
    );

    // Blank text deletes the stored value; an unknown select option deletes too.
    let raw: Map<String, serde_json::Value> = json!({"f-text": "   ", "f-choice": "not-an-option"})
        .as_object()
        .unwrap()
        .clone();
    assert!(
        save_custom_values(&pool, "owner", &member.id, Some(&raw))
            .await?
            .is_empty()
    );
    let remaining: i64 =
        sqlx::query_scalar("SELECT count(*) FROM member_field_values WHERE member_id = $1")
            .bind(&member.id)
            .fetch_one(&pool)
            .await?;
    assert_eq!(remaining, 1); // only the checkbox "false" row survives

    // A missing payload is a no-op, and the foreign owner's field never writes.
    assert!(
        save_custom_values(&pool, "owner", &member.id, None)
            .await?
            .is_empty()
    );
    assert_eq!(list(&pool, "other", 500, 0).await?.total, 0);
    Ok(())
}
