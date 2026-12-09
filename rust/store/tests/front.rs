use solara_domain::front::{FrontFields, create_front_snapshot_signature};
use solara_store::front::{FrontStore, StartOutcome, StoreError};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use std::collections::BTreeMap;

fn tiers(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(member, tier)| ((*member).to_owned(), (*tier).to_owned()))
        .collect()
}

fn fields(
    member_ids: &[&str],
    member_tiers: Option<BTreeMap<String, String>>,
    note: Option<Option<String>>,
    expected_front_id: Option<Option<String>>,
    expected_front_signature: Option<Option<String>>,
) -> FrontFields {
    FrontFields {
        member_ids: member_ids.iter().map(|id| (*id).to_owned()).collect(),
        member_tiers,
        note,
        expected_front_id,
        expected_front_signature,
    }
}

fn started_ms(iso_z: &str) -> i64 {
    // Parse the wire ISO-Z timestamp the way a client would before signing.
    chrono::NaiveDateTime::parse_from_str(iso_z, "%Y-%m-%dT%H:%M:%S%.3fZ")
        .unwrap()
        .and_utc()
        .timestamp_millis()
}

type NotificationRow = (Option<String>, String, String, String, Option<String>);

async fn notification_rows(
    pool: &PgPool,
    recipient: &str,
) -> Result<Vec<NotificationRow>, Box<dyn std::error::Error>> {
    let rows: Vec<NotificationRow> = sqlx::query_as(
        "SELECT actor_system_id, type, title, body, data FROM notifications
         WHERE recipient_system_id = $1 ORDER BY created_at ASC, id ASC",
    )
    .bind(recipient)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

async fn notification_count(
    pool: &PgPool,
    recipient: &str,
) -> Result<i64, Box<dyn std::error::Error>> {
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM notifications WHERE recipient_system_id = $1")
            .bind(recipient)
            .fetch_one(pool)
            .await?;
    Ok(count)
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn front_lifecycle_cas_and_owner_isolation() -> Result<(), Box<dyn std::error::Error>> {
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
        CREATE TEMP TABLE system_friendships (id text primary key, system_a_id text, system_b_id text,
            created_at timestamp);
        CREATE TEMP TABLE system_friend_member_shares (id text primary key, owner_system_id text,
            friend_system_id text, member_id text, visibility text, field_visibility text,
            created_at timestamp, updated_at timestamp);
        CREATE TEMP TABLE notifications (id text primary key, recipient_system_id text,
            actor_system_id text, type text, title text, body text, data text, read_at timestamp,
            created_at timestamp);
        INSERT INTO systems VALUES
            ('owner-a', 'Alpha System'), ('owner-b', 'Beta System'),
            ('owner-c', 'Gamma System'), ('owner-d', 'Delta System');
        INSERT INTO members VALUES
            ('m-a', 'owner-a', 'Alpha', 0),
            ('m-b', 'owner-a', 'Beta', 0),
            ('m-c', 'owner-a', 'Gamma', 1),
            ('m-foreign', 'owner-b', 'Other', 0);
        INSERT INTO system_friendships VALUES
            ('friendship-b', 'owner-a', 'owner-b', now()),
            ('friendship-c', 'owner-c', 'owner-a', now());
        INSERT INTO system_friend_member_shares VALUES
            ('share-a', 'owner-a', 'owner-b', 'm-a', 'profile', NULL, now(), now()),
            ('share-b', 'owner-a', 'owner-b', 'm-b', 'hidden', NULL, now(), now());
        "#,
    )
    .execute(&pool)
    .await?;
    let store = FrontStore::new(pool.clone());

    // Nothing active yet, for either owner.
    assert!(store.current("owner-a").await?.is_none());
    assert!(store.current("owner-b").await?.is_none());

    // POST creates the front; the signature over the returned entry matches
    // the TS algorithm applied to the wire startedAt.
    let base_tiers = tiers(&[("m-a", "primary"), ("m-b", "cofront")]);
    let created = store
        .start(
            "owner-a",
            &fields(
                &["m-a", "m-b"],
                Some(base_tiers.clone()),
                Some(Some("handoff".into())),
                None,
                None,
            ),
        )
        .await?;
    let StartOutcome::Created(first) = &created else {
        panic!("expected Created, got {created:?}");
    };
    assert_eq!(first.member_ids, ["m-a", "m-b"]);
    assert_eq!(first.member_tiers, base_tiers);
    assert_eq!(first.note.as_deref(), Some("handoff"));
    assert!(first.ended_at.is_none());
    assert!(first.started_at.ends_with('Z'));
    assert_eq!(first.raw_member_ids(), r#"["m-a","m-b"]"#);
    let first_signature = first.signature();
    assert!(first_signature.starts_with("v1-"));
    assert_eq!(first_signature.len(), 35);
    assert_eq!(
        first_signature,
        create_front_snapshot_signature(
            &first.id,
            &first.member_ids,
            Some(&first.member_tiers),
            first.note.as_deref(),
            started_ms(&first.started_at),
        )
    );

    // GET returns the same entry; a foreign owner still sees nothing.
    let current = store.current("owner-a").await?.unwrap();
    assert_eq!(current.id, first.id);
    assert_eq!(current.signature(), first_signature);
    assert!(store.current("owner-b").await?.is_none());

    // The Created write notified both friends of owner-a: B sees Alpha only
    // (Beta's share is hidden), C has no shares and gets the generic body,
    // and non-friend D gets nothing.
    let b_rows = notification_rows(&pool, "owner-b").await?;
    assert_eq!(b_rows.len(), 1);
    assert_eq!(b_rows[0].0.as_deref(), Some("owner-a"));
    assert_eq!(b_rows[0].1, "friend_front_changed");
    assert_eq!(b_rows[0].2, "Alpha System updated their front");
    assert_eq!(b_rows[0].3, "Alpha is in front.");
    assert_eq!(
        b_rows[0].4.as_deref(),
        Some(r#"{"ownerSystemId":"owner-a","event":"started","visibleFrontCount":1}"#)
    );
    let c_rows = notification_rows(&pool, "owner-c").await?;
    assert_eq!(c_rows.len(), 1);
    assert_eq!(c_rows[0].2, "Alpha System updated their front");
    assert_eq!(c_rows[0].3, "Their front changed.");
    assert_eq!(
        c_rows[0].4.as_deref(),
        Some(r#"{"ownerSystemId":"owner-a","event":"started","visibleFrontCount":0}"#)
    );
    assert_eq!(notification_count(&pool, "owner-d").await?, 0);

    // CAS: stale id, explicit-null id against an active front, and a stale
    // signature are all rejected without touching the active entry.
    for attempt in [
        fields(&["m-a"], None, None, Some(Some("stale-id".into())), None),
        fields(&["m-a"], None, None, Some(None), None),
        fields(
            &["m-a"],
            None,
            None,
            None,
            Some(Some("v1-00000000000000000000000000000000".into())),
        ),
    ] {
        match store.start("owner-a", &attempt).await {
            Err(StoreError::Conflict) => {}
            other => panic!("expected Conflict, got {other:?}"),
        }
    }
    assert_eq!(
        store.current("owner-a").await?.unwrap().signature(),
        first_signature
    );

    // Members must belong to the session owner (foreign and missing alike).
    for attempt in [
        fields(&["m-foreign"], None, None, None, None),
        fields(&["m-missing"], None, None, None, None),
    ] {
        match store.start("owner-a", &attempt).await {
            Err(StoreError::InvalidMember) => {}
            other => panic!("expected InvalidMember, got {other:?}"),
        }
    }
    match store
        .start("owner-b", &fields(&["m-a"], None, None, None, None))
        .await
    {
        Err(StoreError::InvalidMember) => {}
        other => panic!("expected InvalidMember for foreign owner, got {other:?}"),
    }
    // Rejected writes notify nobody.
    assert_eq!(notification_count(&pool, "owner-b").await?, 1);
    assert_eq!(notification_count(&pool, "owner-c").await?, 1);

    // Same members with a changed note updates in place under a correct CAS.
    let updated = store
        .start(
            "owner-a",
            &fields(
                &["m-a", "m-b"],
                Some(base_tiers.clone()),
                Some(Some("updated".into())),
                Some(Some(first.id.clone())),
                Some(Some(first_signature.clone())),
            ),
        )
        .await?;
    let StartOutcome::Updated(updated) = &updated else {
        panic!("expected Updated, got {updated:?}");
    };
    assert_eq!(updated.id, first.id);
    assert_eq!(updated.started_at, first.started_at);
    assert_eq!(updated.note.as_deref(), Some("updated"));
    let updated_signature = updated.signature();
    assert_ne!(updated_signature, first_signature);

    // Re-sending the same members/tiers/note is the already-in-sync shortcut.
    let unchanged = store
        .start(
            "owner-a",
            &fields(
                &["m-a", "m-b"],
                Some(base_tiers.clone()),
                Some(Some("updated".into())),
                None,
                Some(Some(updated_signature.clone())),
            ),
        )
        .await?;
    let StartOutcome::Unchanged(unchanged) = &unchanged else {
        panic!("expected Unchanged, got {unchanged:?}");
    };
    assert_eq!(unchanged.id, first.id);
    assert_eq!(unchanged.signature(), updated_signature);
    // The same-members shortcuts return before the TS notification fan-out.
    assert_eq!(notification_count(&pool, "owner-b").await?, 1);
    assert_eq!(notification_count(&pool, "owner-c").await?, 1);

    // A different member set replaces the front: the previous entry ends,
    // an archived member may front (TS has no archived filter), and tiers
    // carry over for overlapping members when none are sent.
    let replaced = store
        .start(
            "owner-a",
            &fields(
                &["m-b", "m-c"],
                None,
                None,
                Some(Some(first.id.clone())),
                Some(Some(updated_signature)),
            ),
        )
        .await?;
    let StartOutcome::Created(second) = &replaced else {
        panic!("expected Created, got {replaced:?}");
    };
    assert_ne!(second.id, first.id);
    assert_eq!(second.member_ids, ["m-b", "m-c"]);
    assert_eq!(second.member_tiers, tiers(&[("m-b", "cofront")]));
    assert_eq!(second.note, None);

    let active_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM front_entries WHERE ended_at IS NULL")
            .fetch_one(&pool)
            .await?;
    assert_eq!(active_count, 1);
    let total_count: i64 = sqlx::query_scalar("SELECT count(*) FROM front_entries")
        .fetch_one(&pool)
        .await?;
    assert_eq!(total_count, 2);
    // The replacement notified again; neither Beta (hidden) nor Gamma (no
    // share to B) is visible to B, so B now gets the generic body too.
    let b_rows = notification_rows(&pool, "owner-b").await?;
    assert_eq!(b_rows.len(), 2);
    assert_eq!(b_rows[1].3, "Their front changed.");
    assert_eq!(notification_count(&pool, "owner-c").await?, 2);
    assert_eq!(notification_count(&pool, "owner-d").await?, 0);

    // DELETE with a stale signature conflicts; the correct one ends the
    // front and returns the raw stored row.
    match store
        .end("owner-a", Some("v1-00000000000000000000000000000000"))
        .await
    {
        Err(StoreError::EndConflict) => {}
        other => panic!("expected EndConflict, got {other:?}"),
    }
    assert_eq!(store.current("owner-a").await?.unwrap().id, second.id);
    // The conflicting DELETE notified nobody.
    assert_eq!(notification_count(&pool, "owner-b").await?, 2);
    let ended = store.end("owner-a", Some(&second.signature())).await?;
    assert_eq!(ended.id, second.id);
    assert!(ended.ended_at.is_some());
    assert_eq!(ended.raw_member_ids(), r#"["m-b","m-c"]"#);
    assert_eq!(ended.raw_member_tiers(), Some(r#"{"m-b":"cofront"}"#));
    assert!(store.current("owner-a").await?.is_none());
    // Friends got the ended notification; the non-friend still has nothing.
    for friend in ["owner-b", "owner-c"] {
        let rows = notification_rows(&pool, friend).await?;
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2].0.as_deref(), Some("owner-a"));
        assert_eq!(rows[2].1, "friend_front_changed");
        assert_eq!(rows[2].2, "Alpha System ended their front");
        assert_eq!(rows[2].3, "They are not listing anyone in front right now.");
        assert_eq!(
            rows[2].4.as_deref(),
            Some(r#"{"ownerSystemId":"owner-a","event":"ended","visibleFrontCount":0}"#)
        );
    }
    assert_eq!(notification_count(&pool, "owner-d").await?, 0);

    // No active front: DELETE is NotFound for both owners.
    for owner in ["owner-a", "owner-b"] {
        match store.end(owner, None).await {
            Err(StoreError::NotFound) => {}
            other => panic!("expected NotFound for {owner}, got {other:?}"),
        }
    }

    // DELETE without a signature header ends unconditionally.
    let recreated = store
        .start("owner-a", &fields(&["m-a"], None, None, None, None))
        .await?;
    let StartOutcome::Created(third) = &recreated else {
        panic!("expected Created, got {recreated:?}");
    };
    assert_eq!(third.member_tiers, BTreeMap::new());
    // Recreating notified B (Alpha visible again) and C once more.
    let b_rows = notification_rows(&pool, "owner-b").await?;
    assert_eq!(b_rows.len(), 4);
    assert_eq!(b_rows[3].3, "Alpha is in front.");
    assert_eq!(notification_count(&pool, "owner-c").await?, 4);
    let ended_third = store.end("owner-a", None).await?;
    assert_eq!(ended_third.id, third.id);
    assert!(store.current("owner-a").await?.is_none());
    assert_eq!(notification_count(&pool, "owner-b").await?, 5);
    assert_eq!(notification_count(&pool, "owner-c").await?, 5);
    assert_eq!(notification_count(&pool, "owner-d").await?, 0);
    Ok(())
}
