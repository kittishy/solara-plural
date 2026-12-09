use serde_json::json;
use solara_store::sharing::{
    SharingError, block_account, canonical_friend_pair, default_field_visibility, get_sharing,
    parse_field_visibility, parse_stored_field_visibility, parse_visibility, set_all_visibility,
    set_member_sharing, unblock_account,
};
use sqlx::postgres::PgPoolOptions;

#[test]
fn visibility_parsing_matches_ts() {
    assert_eq!(parse_visibility(Some("hidden")), Some("hidden"));
    assert_eq!(parse_visibility(Some("profile")), Some("profile"));
    assert_eq!(parse_visibility(Some("full")), Some("full"));
    assert_eq!(parse_visibility(Some("FULL")), None);
    assert_eq!(parse_visibility(Some(" full ")), None);
    assert_eq!(parse_visibility(Some("")), None);
    assert_eq!(parse_visibility(None), None);

    let hidden = default_field_visibility("hidden");
    assert!(hidden == default_field_visibility("hidden"));
    assert!(!hidden.pronouns && !hidden.notes && !hidden.avatar_url);
    let full = default_field_visibility("full");
    assert!(full.pronouns && full.notes && full.tags);
    let profile = default_field_visibility("profile");
    assert!(profile.pronouns && profile.avatar_url && !profile.notes);
    // Any other level falls through to the profile defaults.
    assert_eq!(default_field_visibility("bogus"), profile);

    // parseFriendMemberFieldVisibility
    assert_eq!(parse_field_visibility(None), None);
    assert_eq!(parse_field_visibility(Some(&json!(42))), None);
    assert_eq!(parse_field_visibility(Some(&json!([]))), None);
    assert_eq!(parse_field_visibility(Some(&json!({}))), None);
    assert_eq!(parse_field_visibility(Some(&json!({"bogus": true}))), None);
    let notes_on = parse_field_visibility(Some(&json!({"notes": true}))).unwrap();
    assert_eq!(notes_on, full); // profile baseline + notes
    let mixed = parse_field_visibility(Some(&json!({"color": false, "notes": "yes"}))).unwrap();
    assert!(!mixed.color);
    assert!(!mixed.notes); // non-boolean entry ignored, profile default kept
    assert!(mixed.pronouns);

    // parseStoredFieldVisibilityJson
    assert_eq!(parse_stored_field_visibility(None, "full"), full);
    assert_eq!(parse_stored_field_visibility(Some(""), "profile"), profile);
    assert_eq!(
        parse_stored_field_visibility(Some("not json"), "hidden"),
        hidden
    );
    assert_eq!(
        parse_stored_field_visibility(Some(r#"{"x":1}"#), "hidden"),
        hidden
    );
    assert_eq!(
        parse_stored_field_visibility(Some(r#"{"notes":true}"#), "hidden"),
        full
    );

    assert_eq!(canonical_friend_pair("b", "a"), ("a", "b"));
    assert_eq!(canonical_friend_pair("a", "b"), ("a", "b"));
}

async fn count(pool: &sqlx::PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn sharing_lifecycle_and_block_cascade_are_owner_scoped()
-> Result<(), Box<dyn std::error::Error>> {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("SOLARA_TEST_DATABASE_URL")?)
        .await?;
    sqlx::raw_sql(
        r#"
        CREATE TEMP TABLE systems (id text PRIMARY KEY, name text NOT NULL, account_type text NOT NULL DEFAULT 'system');
        CREATE TEMP TABLE members (id text PRIMARY KEY, system_id text NOT NULL, name text NOT NULL, is_archived int NOT NULL DEFAULT 0);
        CREATE TEMP TABLE system_friendships (id text PRIMARY KEY, system_a_id text NOT NULL, system_b_id text NOT NULL,
            UNIQUE (system_a_id, system_b_id));
        CREATE TEMP TABLE system_friend_requests (id text PRIMARY KEY, sender_system_id text NOT NULL,
            receiver_system_id text NOT NULL, status text NOT NULL DEFAULT 'pending');
        CREATE TEMP TABLE system_friend_member_shares (id text PRIMARY KEY, owner_system_id text NOT NULL,
            friend_system_id text NOT NULL, member_id text NOT NULL, visibility text NOT NULL DEFAULT 'profile',
            field_visibility text, created_at timestamp, updated_at timestamp,
            UNIQUE (owner_system_id, friend_system_id, member_id));
        CREATE TEMP TABLE system_blocks (id text PRIMARY KEY, blocker_system_id text NOT NULL,
            blocked_system_id text NOT NULL, created_at timestamp, UNIQUE (blocker_system_id, blocked_system_id));
        INSERT INTO systems VALUES
            ('owner-a', 'A System', 'system'),
            ('owner-b', 'B System', 'system'),
            ('owner-c', 'C System', 'system');
        INSERT INTO members VALUES
            ('m-a1', 'owner-a', 'Alpha', 0),
            ('m-a2', 'owner-a', 'Beta', 0),
            ('m-a3', 'owner-a', 'Archived', 1),
            ('m-b1', 'owner-b', 'Bee', 0);
        INSERT INTO system_friendships VALUES ('fs-ab', 'owner-a', 'owner-b');
        INSERT INTO system_friend_requests VALUES
            ('fr-ab', 'owner-b', 'owner-a', 'pending'),
            ('fr-ab-declined', 'owner-b', 'owner-a', 'declined'),
            ('fr-ac', 'owner-a', 'owner-c', 'pending');
        "#,
    )
    .execute(&pool)
    .await?;

    // GET with no share rows: every owned member (archived included) is
    // hidden with all-false field visibility and a null updatedAt.
    let view = get_sharing(&pool, "owner-a", "owner-b").await?;
    assert_eq!(view.friend.id, "owner-b");
    assert_eq!(view.friend.account_type, "system");
    assert_eq!(view.members.len(), 3);
    assert_eq!(view.members[0].name, "Alpha");
    assert_eq!(view.members[1].name, "Archived");
    assert!(view.members[1].is_archived);
    assert_eq!(view.members[2].name, "Beta");
    for member in &view.members {
        assert_eq!(member.visibility, "hidden");
        assert_eq!(member.field_visibility, default_field_visibility("hidden"));
        assert_eq!(member.updated_at, None);
    }
    assert_eq!(
        serde_json::to_value(&view.members[0])?,
        json!({
            "id": "m-a1",
            "name": "Alpha",
            "isArchived": false,
            "visibility": "hidden",
            "fieldVisibility": {
                "pronouns": false, "description": false, "avatarUrl": false,
                "color": false, "role": false, "tags": false, "notes": false
            },
            "updatedAt": null,
        })
    );

    // PUT one member at profile with notes visible: profile baseline + notes.
    let effective = parse_field_visibility(Some(&json!({"notes": true}))).unwrap();
    let put =
        set_member_sharing(&pool, "owner-a", "owner-b", "m-a1", "profile", &effective).await?;
    assert_eq!(put.member.name, "Alpha");
    assert_eq!(put.friend.id, "owner-b");
    assert_eq!(put.visibility, "profile");
    assert!(put.field_visibility.notes);
    let stored: Option<String> = sqlx::query_scalar(
        "SELECT field_visibility FROM system_friend_member_shares
         WHERE owner_system_id = 'owner-a' AND friend_system_id = 'owner-b' AND member_id = 'm-a1'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(
        stored.as_deref(),
        Some(
            r#"{"pronouns":true,"description":true,"avatarUrl":true,"color":true,"role":true,"tags":true,"notes":true}"#
        )
    );
    let view = get_sharing(&pool, "owner-a", "owner-b").await?;
    assert_eq!(view.members[0].visibility, "profile");
    assert!(view.members[0].field_visibility.notes);
    assert!(
        view.members[0]
            .updated_at
            .as_deref()
            .is_some_and(|s| s.ends_with('Z'))
    );

    // Foreign member ids and foreign owners are refused everywhere.
    let err = set_member_sharing(
        &pool,
        "owner-a",
        "owner-b",
        "m-b1",
        "full",
        &default_field_visibility("full"),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, SharingError::MemberNotFound));
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM system_friend_member_shares WHERE member_id = 'm-b1'"
        )
        .await,
        0
    );
    let err = get_sharing(&pool, "owner-c", "owner-b").await.unwrap_err();
    assert!(matches!(err, SharingError::ActiveFriendshipRequired));
    let err = set_all_visibility(&pool, "owner-c", "owner-b", "full")
        .await
        .unwrap_err();
    assert!(matches!(err, SharingError::ActiveFriendshipRequired));
    let err = set_member_sharing(
        &pool,
        "owner-c",
        "owner-b",
        "m-b1",
        "full",
        &default_field_visibility("full"),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, SharingError::ActiveFriendshipRequired));
    let err = get_sharing(&pool, "owner-a", "missing").await.unwrap_err();
    assert!(matches!(err, SharingError::FriendAccountNotFound));
    // A's share of m-a1 survived every refused write.
    assert_eq!(
        get_sharing(&pool, "owner-a", "owner-b").await?.members[0].visibility,
        "profile"
    );

    // PUT may target an archived member, but PATCH-all replaces the pair's
    // shares with only the non-archived members and reports their count.
    let archived_put = set_member_sharing(
        &pool,
        "owner-a",
        "owner-b",
        "m-a3",
        "full",
        &default_field_visibility("full"),
    )
    .await?;
    assert_eq!(archived_put.member.id, "m-a3");
    let patched = set_all_visibility(&pool, "owner-a", "owner-b", "profile").await?;
    assert_eq!(patched.count, 2);
    assert_eq!(patched.visibility, "profile");
    let view = get_sharing(&pool, "owner-a", "owner-b").await?;
    assert_eq!(view.members[0].visibility, "profile");
    assert!(!view.members[0].field_visibility.notes); // profile default replaced notes:true
    assert_eq!(view.members[1].visibility, "hidden"); // archived share dropped
    assert_eq!(view.members[2].visibility, "profile");
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM system_friend_member_shares WHERE owner_system_id = 'owner-a'"
        )
        .await,
        2
    );

    // Reverse-direction shares are independent of A's writes.
    let reverse = set_all_visibility(&pool, "owner-b", "owner-a", "profile").await?;
    assert_eq!(reverse.count, 1);
    let hidden_one = set_member_sharing(
        &pool,
        "owner-a",
        "owner-b",
        "m-a1",
        "hidden",
        &default_field_visibility("hidden"),
    )
    .await?;
    assert_eq!(hidden_one.visibility, "hidden");
    let view = get_sharing(&pool, "owner-a", "owner-b").await?;
    assert_eq!(view.members[0].visibility, "hidden");
    assert_eq!(view.members[0].updated_at, None);
    assert_eq!(view.members[2].visibility, "profile");
    let patched_hidden = set_all_visibility(&pool, "owner-a", "owner-b", "hidden").await?;
    assert_eq!(patched_hidden.count, 2);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM system_friend_member_shares WHERE owner_system_id = 'owner-a'"
        )
        .await,
        0
    );
    let reverse_view = get_sharing(&pool, "owner-b", "owner-a").await?;
    assert_eq!(reverse_view.members[0].visibility, "profile");

    // Blocking a missing account reports the TS account error.
    let err = block_account(&pool, "owner-a", "missing")
        .await
        .unwrap_err();
    assert!(matches!(err, SharingError::AccountNotFound));
    assert_eq!(count(&pool, "SELECT count(*) FROM system_blocks").await, 0);

    // Re-share both directions, then block: friendship, pending requests,
    // and shares in either direction are removed in the same operation.
    set_all_visibility(&pool, "owner-a", "owner-b", "full").await?;
    let blocked = block_account(&pool, "owner-a", "owner-b").await?;
    assert!(blocked.created);
    assert!(blocked.block_id.is_some());
    assert!(
        blocked
            .created_at
            .as_deref()
            .is_some_and(|s| s.ends_with('Z'))
    );
    assert_eq!(blocked.account.id, "owner-b");
    assert_eq!(
        count(&pool, "SELECT count(*) FROM system_friendships").await,
        0
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM system_friend_member_shares").await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM system_friend_requests WHERE id = 'fr-ab'"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM system_friend_requests WHERE id = 'fr-ab-declined'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM system_friend_requests WHERE id = 'fr-ac'"
        )
        .await,
        1
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM system_blocks").await, 1);

    // While blocked, sharing is refused from either side.
    let err = get_sharing(&pool, "owner-a", "owner-b").await.unwrap_err();
    assert!(matches!(err, SharingError::Blocked));
    let err = get_sharing(&pool, "owner-b", "owner-a").await.unwrap_err();
    assert!(matches!(err, SharingError::Blocked));
    let err = set_all_visibility(&pool, "owner-a", "owner-b", "full")
        .await
        .unwrap_err();
    assert!(matches!(err, SharingError::Blocked));

    // Re-blocking is idempotent: no new row, null id/timestamp like TS.
    let again = block_account(&pool, "owner-a", "owner-b").await?;
    assert!(!again.created);
    assert_eq!(again.block_id, None);
    assert_eq!(again.created_at, None);
    assert_eq!(count(&pool, "SELECT count(*) FROM system_blocks").await, 1);

    // Unblock is directional and does not restore the friendship.
    let err = unblock_account(&pool, "owner-b", "owner-a")
        .await
        .unwrap_err();
    assert!(matches!(err, SharingError::BlockNotFound));
    assert_eq!(count(&pool, "SELECT count(*) FROM system_blocks").await, 1);
    unblock_account(&pool, "owner-a", "owner-b").await?;
    let err = unblock_account(&pool, "owner-a", "owner-b")
        .await
        .unwrap_err();
    assert!(matches!(err, SharingError::BlockNotFound));
    let err = get_sharing(&pool, "owner-a", "owner-b").await.unwrap_err();
    assert!(matches!(err, SharingError::ActiveFriendshipRequired));

    Ok(())
}
