use serde_json::json;
use solara_store::notifications::{
    Notification, list, mark_all_read, parse_data, parse_limit, set_read, unread_count,
};
use sqlx::postgres::PgPoolOptions;

fn ids(rows: &[Notification]) -> Vec<&str> {
    rows.iter().map(|row| row.id.as_str()).collect()
}

fn by_id<'a>(rows: &'a [Notification], id: &str) -> &'a Notification {
    rows.iter().find(|row| row.id == id).unwrap()
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn notifications_are_owner_scoped_ordered_and_markable()
-> Result<(), Box<dyn std::error::Error>> {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("SOLARA_TEST_DATABASE_URL")?)
        .await?;
    sqlx::raw_sql(
        r#"
        CREATE TEMP TABLE notifications (
            id text PRIMARY KEY,
            recipient_system_id text NOT NULL,
            actor_system_id text,
            type text NOT NULL,
            title text NOT NULL,
            body text NOT NULL,
            data text,
            read_at timestamp,
            created_at timestamp NOT NULL
        );
        CREATE TEMP TABLE systems (id text PRIMARY KEY, name text NOT NULL);
        CREATE TEMP TABLE members (id text PRIMARY KEY, system_id text NOT NULL, name text NOT NULL);
        CREATE TEMP TABLE front_entries (
            id text PRIMARY KEY, system_id text NOT NULL, member_ids text NOT NULL,
            member_tiers text, started_at timestamp NOT NULL, ended_at timestamp,
            note text, created_at timestamp NOT NULL
        );
        CREATE TEMP TABLE system_friend_member_shares (
            id text PRIMARY KEY, owner_system_id text NOT NULL, friend_system_id text NOT NULL,
            member_id text NOT NULL, visibility text NOT NULL DEFAULT 'profile',
            field_visibility text, created_at timestamp, updated_at timestamp
        );
        INSERT INTO systems VALUES ('owner', 'Owner'), ('other', 'Other'), ('actor', 'Riley');
        INSERT INTO members VALUES
            ('am1', 'actor', 'Alex'),
            ('am2', 'actor', 'Sam'),
            ('am3', 'actor', 'Ghost'),
            ('am4', 'actor', 'Jordan');
        -- am3 is hidden from the recipient; am4 has no share row at all.
        INSERT INTO system_friend_member_shares (id, owner_system_id, friend_system_id, member_id, visibility)
        VALUES
            ('share-1', 'actor', 'owner', 'am1', 'profile'),
            ('share-2', 'actor', 'owner', 'am2', 'full'),
            ('share-3', 'actor', 'owner', 'am3', 'hidden');
        INSERT INTO front_entries (id, system_id, member_ids, started_at, ended_at, created_at) VALUES
            ('fe0', 'actor', '["am4"]', '2025-12-01 09:00:00', '2025-12-02 09:00:00', '2025-12-01 09:00:00'),
            ('fe1', 'actor', '["am1"]', '2026-01-01 09:00:00', NULL, '2026-01-01 09:00:00');
        INSERT INTO notifications
            (id, recipient_system_id, actor_system_id, type, title, body, data, read_at, created_at)
        VALUES
            ('n1', 'owner', 'other', 'front-flip', 'First', 'Body 1', '{"memberId":"m1"}', NULL, '2026-01-01 10:00:00'),
            ('n2', 'owner', NULL, 'mention', 'Second', 'Body 2', '[1,2]', NULL, '2026-01-02 10:00:00'),
            ('n3', 'owner', 'owner', 'system', 'Third', 'Body 3', 'not json', '2026-01-03 09:00:00', '2026-01-03 10:00:00'),
            ('nf1', 'owner', 'actor', 'friend_front_changed', 'STALE TITLE', 'Stale Body', '{"ownerSystemId":"actor","event":"started","visibleFrontCount":99}', NULL, '2026-01-05 10:00:00'),
            ('nf2', 'owner', 'actor', 'friend_front_changed', 'STALE TWO', 'Stale Two', '{"ownerSystemId":"actor","event":"started"}', NULL, '2026-01-05 11:00:00'),
            ('n-foreign', 'other', 'owner', 'mention', 'Foreign', 'Secret', '{"memberId":"m9"}', NULL, '2026-01-04 10:00:00');
        "#,
    )
    .execute(&pool)
    .await?;

    // TS parseLimit/parseData semantics, mirrored in the store helpers.
    assert_eq!(parse_limit(None), 30);
    assert_eq!(parse_limit(Some("")), 30);
    assert_eq!(parse_limit(Some("abc")), 30);
    assert_eq!(parse_limit(Some("0")), 1);
    assert_eq!(parse_limit(Some("-5")), 1);
    assert_eq!(parse_limit(Some("12xyz")), 12);
    assert_eq!(parse_limit(Some(" 7")), 7);
    assert_eq!(parse_limit(Some("100")), 80);
    assert_eq!(
        parse_data(Some(r#"{"memberId":"m1"}"#)),
        Some(json!({"memberId": "m1"}))
    );
    assert_eq!(parse_data(Some("[1,2]")), None);
    assert_eq!(parse_data(Some("not json")), None);
    assert_eq!(parse_data(Some("")), None);
    assert_eq!(parse_data(None), None);

    // Newest first, limited, and isolated to the session owner. The stored
    // friend_front_changed snapshots are replaced with the live front
    // (fe1: Alex, visible) at read time.
    let rows = list(&pool, "owner", 30, false).await?;
    assert_eq!(ids(&rows), vec!["nf2", "nf1", "n3", "n2", "n1"]);
    assert_eq!(unread_count(&pool, "owner").await?, 4);
    let nf1 = by_id(&rows, "nf1");
    assert_eq!(nf1.title, "Riley updated their front");
    assert_eq!(nf1.body, "Alex is in front.");
    assert_eq!(
        parse_data(nf1.data.as_deref()),
        Some(json!({"ownerSystemId": "actor", "event": "started", "visibleFrontCount": 1}))
    );
    let nf2 = by_id(&rows, "nf2");
    assert_eq!(nf2.title, "Riley updated their front");
    assert_eq!(nf2.body, "Alex is in front.");
    // No visibleFrontCount key in the stored data: nothing is added.
    assert_eq!(
        nf2.data.as_deref(),
        Some(r#"{"ownerSystemId":"actor","event":"started"}"#)
    );
    assert_eq!(
        serde_json::to_value(by_id(&rows, "n1"))?,
        json!({
            "id": "n1",
            "recipientSystemId": "owner",
            "actorSystemId": "other",
            "type": "front-flip",
            "title": "First",
            "body": "Body 1",
            "data": "{\"memberId\":\"m1\"}",
            "readAt": null,
            "createdAt": "2026-01-01T10:00:00.000Z",
        })
    );
    assert_eq!(
        parse_data(by_id(&rows, "n1").data.as_deref()),
        Some(json!({"memberId": "m1"}))
    );
    assert_eq!(parse_data(by_id(&rows, "n2").data.as_deref()), None);
    assert_eq!(parse_data(by_id(&rows, "n3").data.as_deref()), None);

    assert_eq!(
        ids(&list(&pool, "owner", 2, false).await?),
        vec!["nf2", "nf1"]
    );
    assert_eq!(
        ids(&list(&pool, "owner", 30, true).await?),
        vec!["nf2", "nf1", "n2", "n1"]
    );
    assert_eq!(
        ids(&list(&pool, "other", 30, false).await?),
        vec!["n-foreign"]
    );
    assert_eq!(unread_count(&pool, "other").await?, 1);
    assert!(list(&pool, "missing", 30, false).await?.is_empty());
    assert_eq!(unread_count(&pool, "missing").await?, 0);

    // Marking one read sets read_at for the owner only.
    let marked = set_read(&pool, "owner", "n1", true).await?.unwrap();
    assert_eq!(marked.id, "n1");
    assert!(marked.read_at.is_some_and(|read_at| read_at.ends_with('Z')));
    assert_eq!(marked.data.as_deref(), Some(r#"{"memberId":"m1"}"#));
    assert_eq!(unread_count(&pool, "owner").await?, 3);
    assert_eq!(
        ids(&list(&pool, "owner", 30, true).await?),
        vec!["nf2", "nf1", "n2"]
    );

    // Unmarking (PATCH {"read":false}) clears read_at again.
    let unmarked = set_read(&pool, "owner", "n1", false).await?.unwrap();
    assert_eq!(unmarked.read_at, None);
    assert_eq!(unread_count(&pool, "owner").await?, 4);
    assert!(set_read(&pool, "owner", "n1", true).await?.is_some());
    assert_eq!(unread_count(&pool, "owner").await?, 3);

    // A foreign id is refused for the other owner and stays untouched.
    assert!(set_read(&pool, "owner", "n-foreign", true).await?.is_none());
    assert!(set_read(&pool, "owner", "missing", true).await?.is_none());
    assert_eq!(unread_count(&pool, "other").await?, 1);
    let foreign = list(&pool, "other", 30, false).await?;
    assert_eq!(foreign[0].read_at, None);

    // The live front changes after the notifications were stored: the list
    // now shows two visible names (plural), hiding Ghost and the unshared
    // Jordan never appears.
    sqlx::raw_sql(
        r#"
        UPDATE front_entries SET ended_at = '2026-01-06 09:00:00' WHERE id = 'fe1';
        INSERT INTO front_entries (id, system_id, member_ids, started_at, ended_at, created_at)
        VALUES ('fe2', 'actor', '["am1","am2","am3"]', '2026-01-06 10:00:00', NULL, '2026-01-06 10:00:00');
        "#,
    )
    .execute(&pool)
    .await?;
    let rows = list(&pool, "owner", 30, false).await?;
    let nf1 = by_id(&rows, "nf1");
    assert_eq!(nf1.title, "Riley updated their front");
    assert_eq!(nf1.body, "Alex, Sam are in front.");
    assert_eq!(
        parse_data(nf1.data.as_deref()),
        Some(json!({"ownerSystemId": "actor", "event": "started", "visibleFrontCount": 2}))
    );
    assert_eq!(by_id(&rows, "nf2").body, "Alex, Sam are in front.");
    // Non-front notifications pass through unchanged.
    let n1 = by_id(&rows, "n1");
    assert_eq!((n1.title.as_str(), n1.body.as_str()), ("First", "Body 1"));
    assert_eq!(n1.data.as_deref(), Some(r#"{"memberId":"m1"}"#));
    assert_eq!(by_id(&rows, "n3").title, "Third");

    // A live front with a visible member plus hidden/unshared members:
    // only the visible name is listed.
    sqlx::raw_sql(
        r#"
        UPDATE front_entries SET ended_at = '2026-01-07 09:00:00' WHERE id = 'fe2';
        INSERT INTO front_entries (id, system_id, member_ids, started_at, ended_at, created_at)
        VALUES ('fe3', 'actor', '["am2","am3","am4"]', '2026-01-07 10:00:00', NULL, '2026-01-07 10:00:00');
        "#,
    )
    .execute(&pool)
    .await?;
    let rows = list(&pool, "owner", 30, false).await?;
    let nf1 = by_id(&rows, "nf1");
    assert_eq!(nf1.body, "Sam is in front.");
    assert_eq!(
        parse_data(nf1.data.as_deref()),
        Some(json!({"ownerSystemId": "actor", "event": "started", "visibleFrontCount": 1}))
    );

    // A live front where nobody is visible to this recipient.
    sqlx::raw_sql(
        r#"
        UPDATE front_entries SET ended_at = '2026-01-08 09:00:00' WHERE id = 'fe3';
        INSERT INTO front_entries (id, system_id, member_ids, started_at, ended_at, created_at)
        VALUES ('fe4', 'actor', '["am3","am4"]', '2026-01-08 10:00:00', NULL, '2026-01-08 10:00:00');
        "#,
    )
    .execute(&pool)
    .await?;
    let rows = list(&pool, "owner", 30, false).await?;
    let nf1 = by_id(&rows, "nf1");
    assert_eq!(nf1.title, "Riley updated their front");
    assert_eq!(nf1.body, "Their front changed.");
    assert_eq!(
        parse_data(nf1.data.as_deref()),
        Some(json!({"ownerSystemId": "actor", "event": "started", "visibleFrontCount": 0}))
    );

    // No active front at all: the ended strings, regardless of the stored
    // event, and a recomputed count of zero.
    sqlx::query("UPDATE front_entries SET ended_at = '2026-01-09 09:00:00' WHERE id = 'fe4'")
        .execute(&pool)
        .await?;
    let rows = list(&pool, "owner", 30, false).await?;
    let nf1 = by_id(&rows, "nf1");
    assert_eq!(nf1.title, "Riley ended their front");
    assert_eq!(nf1.body, "They are not listing anyone in front right now.");
    assert_eq!(
        parse_data(nf1.data.as_deref()),
        Some(json!({"ownerSystemId": "actor", "event": "started", "visibleFrontCount": 0}))
    );
    assert_eq!(by_id(&rows, "nf2").title, "Riley ended their front");

    // Enrichment is list-only: marking one read still returns the stored
    // snapshot row, exactly like the TS PATCH handler.
    let marked = set_read(&pool, "owner", "nf1", true).await?.unwrap();
    assert_eq!(marked.title, "STALE TITLE");
    assert_eq!(marked.body, "Stale Body");
    assert!(marked.read_at.is_some_and(|read_at| read_at.ends_with('Z')));
    assert_eq!(unread_count(&pool, "owner").await?, 2);

    // Read-all marks only the owner's still-unread rows (nf2 and n2 here).
    assert_eq!(mark_all_read(&pool, "owner").await?, 2);
    assert_eq!(unread_count(&pool, "owner").await?, 0);
    assert!(list(&pool, "owner", 30, true).await?.is_empty());
    assert_eq!(mark_all_read(&pool, "owner").await?, 0);
    assert_eq!(unread_count(&pool, "other").await?, 1);

    Ok(())
}
