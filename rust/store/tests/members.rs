use serde_json::json;
use solara_store::members::list;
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
