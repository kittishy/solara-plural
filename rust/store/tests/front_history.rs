use chrono::NaiveDateTime;
use solara_store::front_history::{
    FrontHistoryStore, HistoryFields, StoreError, parse_datetime_local_value,
};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use std::collections::BTreeMap;

fn dt(text: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S").unwrap()
}

fn fields(
    member_ids: &[&str],
    member_tiers: &[(&str, &str)],
    started_at: &str,
    ended_at: &str,
    note: Option<&str>,
) -> HistoryFields {
    HistoryFields {
        member_ids: member_ids.iter().map(|id| (*id).to_owned()).collect(),
        member_tiers: member_tiers
            .iter()
            .map(|(member, tier)| ((*member).to_owned(), (*tier).to_owned()))
            .collect(),
        started_at: dt(started_at),
        ended_at: dt(ended_at),
        note: note.map(str::to_owned),
    }
}

#[test]
fn parses_js_datetime_values() {
    // Client `toISOString()` shape.
    assert_eq!(
        parse_datetime_local_value("2024-01-02T03:04:05.123Z"),
        NaiveDateTime::parse_from_str("2024-01-02T03:04:05.123", "%Y-%m-%dT%H:%M:%S%.f").ok()
    );
    // Offset values convert to UTC.
    assert_eq!(
        parse_datetime_local_value("2024-01-02T05:04:05+02:00"),
        Some(dt("2024-01-02T03:04:05"))
    );
    // Naive datetime-local values are taken as UTC.
    assert_eq!(
        parse_datetime_local_value("2024-01-02T03:04"),
        Some(dt("2024-01-02T03:04:00"))
    );
    // Bare dates are UTC midnight, like JS ISO date parsing.
    assert_eq!(
        parse_datetime_local_value("2024-01-02"),
        Some(dt("2024-01-02T00:00:00"))
    );
    assert_eq!(parse_datetime_local_value(""), None);
    assert_eq!(parse_datetime_local_value("not-a-date"), None);
}

async fn entry_count(pool: &PgPool) -> Result<i64, Box<dyn std::error::Error>> {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM front_entries")
        .fetch_one(pool)
        .await?;
    Ok(count)
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn front_history_isolation_order_and_retroactive_edit()
-> Result<(), Box<dyn std::error::Error>> {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("SOLARA_TEST_DATABASE_URL")?)
        .await?;
    sqlx::raw_sql(
        r#"
        CREATE TEMP TABLE systems (id text primary key, name text);
        CREATE TEMP TABLE members (id text primary key, system_id text, name text, is_archived int);
        CREATE TEMP TABLE front_entries (id text primary key, system_id text, member_ids text not null,
            member_tiers text, started_at timestamp not null, ended_at timestamp, note text,
            created_at timestamp not null);
        INSERT INTO systems VALUES ('owner-a', 'Alpha System'), ('owner-b', 'Beta System');
        INSERT INTO members VALUES
            ('m-a', 'owner-a', 'Alpha', 0),
            ('m-b', 'owner-a', 'Beta', 0),
            ('m-x', 'owner-b', 'Other', 0);
        "#,
    )
    .execute(&pool)
    .await?;
    let store = FrontHistoryStore::new(pool.clone());

    // Retroactive creates for owner-a (inserted out of start order).
    let oldest = store
        .create(
            "owner-a",
            &fields(
                &["m-a"],
                &[("m-a", "primary")],
                "2024-01-02T10:00:00",
                "2024-01-02T11:00:00",
                Some("oldest"),
            ),
        )
        .await?;
    assert_eq!(oldest.member_ids, ["m-a"]);
    assert_eq!(
        oldest.member_tiers,
        BTreeMap::from([("m-a".to_owned(), "primary".to_owned())])
    );
    assert_eq!(oldest.started_at, "2024-01-02T10:00:00.000Z");
    assert_eq!(oldest.ended_at.as_deref(), Some("2024-01-02T11:00:00.000Z"));
    assert_eq!(oldest.note.as_deref(), Some("oldest"));
    assert!(oldest.created_at.ends_with('Z'));

    let newest = store
        .create(
            "owner-a",
            &fields(
                &["m-a", "m-b"],
                &[("m-b", "cofront")],
                "2024-01-05T09:00:00",
                "2024-01-05T12:00:00",
                None,
            ),
        )
        .await?;
    assert_eq!(newest.note, None);

    let middle = store
        .create(
            "owner-a",
            &fields(
                &["m-b"],
                &[],
                "2024-01-03T08:00:00",
                "2024-01-03T09:30:00",
                Some("middle"),
            ),
        )
        .await?;

    // Owner-b has an entry starting later than all of owner-a's, plus
    // owner-a has a still-active entry that history must exclude.
    let foreign = store
        .create(
            "owner-b",
            &fields(
                &["m-x"],
                &[],
                "2024-01-06T10:00:00",
                "2024-01-06T11:00:00",
                Some("foreign"),
            ),
        )
        .await?;
    sqlx::raw_sql(
        "INSERT INTO front_entries VALUES ('active-a', 'owner-a', '[\"m-a\"]', '{}',
            '2024-01-07 10:00:00', NULL, 'active', '2024-01-07 10:00:00')",
    )
    .execute(&pool)
    .await?;
    assert_eq!(entry_count(&pool).await?, 5);

    // List: owner isolation, ended-only, newest started_at first.
    let history = store.list("owner-a", 50, 0).await?;
    let ids: Vec<&str> = history.iter().map(|entry| entry.id.as_str()).collect();
    assert_eq!(
        ids,
        [newest.id.as_str(), middle.id.as_str(), oldest.id.as_str()]
    );
    assert!(history.iter().all(|entry| entry.ended_at.is_some()));
    assert_eq!(history[0].member_ids, ["m-a", "m-b"]);
    assert_eq!(history[1].member_tiers, BTreeMap::new());

    let foreign_history = store.list("owner-b", 50, 0).await?;
    assert_eq!(foreign_history.len(), 1);
    assert_eq!(foreign_history[0].id, foreign.id);
    assert!(store.list("owner-missing", 50, 0).await?.is_empty());

    // Pagination slices the same ordering.
    let page = store.list("owner-a", 1, 1).await?;
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].id, middle.id);
    let tail = store.list("owner-a", 1, 2).await?;
    assert_eq!(tail[0].id, oldest.id);
    assert!(store.list("owner-a", 50, 3).await?.is_empty());

    // Members must belong to the session owner; duplicates count once in
    // the membership query, so they are rejected like in TS.
    for attempt in [
        fields(
            &["m-x"],
            &[],
            "2024-02-01T10:00:00",
            "2024-02-01T11:00:00",
            None,
        ),
        fields(
            &["m-a", "m-a"],
            &[],
            "2024-02-01T10:00:00",
            "2024-02-01T11:00:00",
            None,
        ),
    ] {
        match store.create("owner-a", &attempt).await {
            Err(StoreError::InvalidMember) => {}
            other => panic!("expected InvalidMember, got {other:?}"),
        }
    }
    assert_eq!(entry_count(&pool).await?, 5);

    // Retroactive PUT: full-field replace of the oldest entry, in place.
    let edited = store
        .update(
            "owner-a",
            &oldest.id,
            &fields(
                &["m-b"],
                &[("m-b", "guest")],
                "2024-02-01T07:00:00",
                "2024-02-01T08:15:00",
                None,
            ),
        )
        .await?;
    assert_eq!(edited.id, oldest.id);
    assert_eq!(edited.member_ids, ["m-b"]);
    assert_eq!(
        edited.member_tiers,
        BTreeMap::from([("m-b".to_owned(), "guest".to_owned())])
    );
    assert_eq!(edited.started_at, "2024-02-01T07:00:00.000Z");
    assert_eq!(edited.ended_at.as_deref(), Some("2024-02-01T08:15:00.000Z"));
    assert_eq!(edited.note, None);
    assert_eq!(edited.created_at, oldest.created_at);

    // The edited entry is now the newest in history; count is unchanged.
    let history = store.list("owner-a", 50, 0).await?;
    assert_eq!(history[0].id, oldest.id);
    assert_eq!(history.len(), 3);
    assert_eq!(entry_count(&pool).await?, 5);

    // A foreign id is NotFound (TS 404), and the foreign row is untouched.
    match store
        .update(
            "owner-a",
            &foreign.id,
            &fields(
                &["m-a"],
                &[],
                "2024-03-01T10:00:00",
                "2024-03-01T11:00:00",
                Some("hijack"),
            ),
        )
        .await
    {
        Err(StoreError::NotFound) => {}
        other => panic!("expected NotFound for foreign id, got {other:?}"),
    }
    let foreign_after = store.list("owner-b", 50, 0).await?;
    assert_eq!(foreign_after[0].id, foreign.id);
    assert_eq!(foreign_after[0].note.as_deref(), Some("foreign"));
    assert_eq!(foreign_after[0].started_at, foreign.started_at);

    // Missing ids are NotFound too, ahead of member validation.
    match store
        .update(
            "owner-a",
            "no-such-id",
            &fields(
                &["m-x"],
                &[],
                "2024-03-01T10:00:00",
                "2024-03-01T11:00:00",
                None,
            ),
        )
        .await
    {
        Err(StoreError::NotFound) => {}
        other => panic!("expected NotFound for missing id, got {other:?}"),
    }

    // Editing an own entry with a foreign member is InvalidMember and
    // leaves the row unchanged.
    match store
        .update(
            "owner-a",
            &middle.id,
            &fields(
                &["m-x"],
                &[],
                "2024-03-01T10:00:00",
                "2024-03-01T11:00:00",
                None,
            ),
        )
        .await
    {
        Err(StoreError::InvalidMember) => {}
        other => panic!("expected InvalidMember on update, got {other:?}"),
    }
    let history = store.list("owner-a", 50, 0).await?;
    let middle_after = history.iter().find(|entry| entry.id == middle.id).unwrap();
    assert_eq!(middle_after.note.as_deref(), Some("middle"));
    assert_eq!(middle_after.member_ids, ["m-b"]);

    Ok(())
}
