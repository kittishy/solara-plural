use solara_store::friends::{
    FriendDetailError, RespondAction, RespondError, SendError, SendOutcome, delete_friend,
    get_friend, list_friends, respond_request, send_request,
};
use sqlx::postgres::PgPoolOptions;

const A: &str = "sys-a";
const B: &str = "sys-b";
const C: &str = "sys-c";

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn friends_lifecycle_stays_within_the_pair() -> Result<(), Box<dyn std::error::Error>> {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("SOLARA_TEST_DATABASE_URL")?)
        .await?;
    sqlx::raw_sql(
        r#"
        CREATE TEMP TABLE systems (id text PRIMARY KEY, name text, description text,
            account_type text, avatar_mode text, avatar_emoji text, avatar_url text, email text UNIQUE);
        CREATE TEMP TABLE system_friendships (id text PRIMARY KEY, system_a_id text,
            system_b_id text, created_at timestamp, UNIQUE (system_a_id, system_b_id));
        CREATE TEMP TABLE system_friend_requests (id text PRIMARY KEY, sender_system_id text,
            receiver_system_id text, status text, message text, created_at timestamp, responded_at timestamp);
        CREATE TEMP TABLE system_blocks (id text PRIMARY KEY, blocker_system_id text,
            blocked_system_id text, created_at timestamp);
        CREATE TEMP TABLE system_friend_member_shares (id text PRIMARY KEY, owner_system_id text,
            friend_system_id text, member_id text, visibility text, field_visibility text,
            created_at timestamp, updated_at timestamp);
        CREATE TEMP TABLE members (id text PRIMARY KEY, system_id text, name text, pronouns text,
            avatar_url text, description text, color text, role text, tags text, notes text,
            is_archived int, created_at timestamp, updated_at timestamp);
        CREATE TEMP TABLE front_entries (id text PRIMARY KEY, system_id text, member_ids text,
            started_at timestamp, ended_at timestamp, created_at timestamp);
        CREATE TEMP TABLE notifications (id text PRIMARY KEY, recipient_system_id text,
            actor_system_id text, type text, title text, body text, data text,
            read_at timestamp, created_at timestamp);
        INSERT INTO systems (id, name, description, account_type, avatar_mode, avatar_emoji, avatar_url, email) VALUES
            ('sys-a', 'Alpha', 'a system', 'system', 'emoji', 'A', NULL, 'a@example.test'),
            ('sys-b', 'Beta', 'b system', 'system', 'emoji', 'B', NULL, 'b@example.test'),
            ('sys-c', 'Gamma', NULL, 'system', 'emoji', 'C', NULL, 'c@example.test');
        INSERT INTO members (id, system_id, name, pronouns, avatar_url, description, color, role, tags, notes, is_archived, created_at, updated_at) VALUES
            ('m-b1', 'sys-b', 'Bee', 'she/her', 'https://example.test/b.png', 'bee desc', '#112233', 'host', '["calm","bright"]', 'secret', 0, '2026-01-01 00:00:00', '2026-01-01 00:00:00'),
            ('m-b-arch', 'sys-b', 'Archived Bee', NULL, NULL, NULL, NULL, NULL, '[]', NULL, 1, '2026-01-01 00:00:00', '2026-01-01 00:00:00'),
            ('m-a1', 'sys-a', 'Ay', NULL, NULL, 'ay desc', NULL, NULL, '[]', NULL, 0, '2026-01-01 00:00:00', '2026-01-01 00:00:00');
        INSERT INTO system_friend_member_shares (id, owner_system_id, friend_system_id, member_id, visibility, field_visibility) VALUES
            ('share-b1', 'sys-b', 'sys-a', 'm-b1', 'profile', NULL),
            ('share-barch', 'sys-b', 'sys-a', 'm-b-arch', 'profile', NULL),
            ('share-a1', 'sys-a', 'sys-b', 'm-a1', 'hidden', NULL);
        INSERT INTO front_entries (id, system_id, member_ids, started_at, ended_at) VALUES
            ('front-b', 'sys-b', '["m-b1","m-b-arch"]', '2026-01-02 03:04:05', NULL),
            ('front-a', 'sys-a', '["m-a1"]', '2026-01-02 04:05:06', NULL);
        "#,
    )
    .execute(&pool)
    .await?;

    // Empty state for A.
    let initial = list_friends(&pool, A).await?.expect("account exists");
    assert_eq!(initial.account.id, A);
    assert_eq!(initial.account.email, "a@example.test");
    assert!(initial.friends.is_empty());
    assert!(initial.incoming_requests.is_empty());
    assert!(initial.outgoing_requests.is_empty());
    assert!(initial.blocks.blocked_by_me.is_empty());
    assert!(initial.blocks.blocked_me.is_empty());
    assert!(list_friends(&pool, "missing").await?.is_none());

    // Unknown email, self-request, then a real A -> B request.
    let err = send_request(&pool, A, "nobody@example.test", None)
        .await
        .unwrap_err();
    assert!(matches!(err, SendError::ReceiverNotFound));
    let err = send_request(&pool, A, "a@example.test", None)
        .await
        .unwrap_err();
    assert!(matches!(err, SendError::SelfRequest));

    let (request_id, _) = match send_request(&pool, A, "b@example.test", Some("hi B")).await? {
        SendOutcome::Created {
            request_id,
            created_at,
            to,
        } => {
            assert!(created_at.ends_with('Z'));
            assert_eq!(to.id, B);
            assert_eq!(to.name, "Beta");
            (request_id, ())
        }
        other => panic!("expected Created, got {other:?}"),
    };

    // Duplicates are refused while the request is pending.
    let err = send_request(&pool, A, "b@example.test", None)
        .await
        .unwrap_err();
    assert!(matches!(err, SendError::AlreadyPending));

    // Pending requests show on the correct sides only.
    let a_list = list_friends(&pool, A).await?.expect("account exists");
    assert_eq!(a_list.outgoing_requests.len(), 1);
    assert_eq!(a_list.outgoing_requests[0].request_id, request_id);
    assert_eq!(a_list.outgoing_requests[0].to.id, B);
    assert_eq!(a_list.outgoing_requests[0].message.as_deref(), Some("hi B"));
    assert!(a_list.incoming_requests.is_empty());

    let b_list = list_friends(&pool, B).await?.expect("account exists");
    assert_eq!(b_list.incoming_requests.len(), 1);
    assert_eq!(b_list.incoming_requests[0].from.id, A);
    assert_eq!(b_list.incoming_requests[0].message.as_deref(), Some("hi B"));
    assert!(b_list.outgoing_requests.is_empty());

    let notification_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM notifications WHERE recipient_system_id = $1")
            .bind(B)
            .fetch_one(&pool)
            .await?;
    assert_eq!(notification_count, 1);

    // Foreign access is refused before acceptance: C can neither respond
    // nor view the pair, and the sender cannot accept their own request.
    let err = respond_request(&pool, C, &request_id, RespondAction::Accept)
        .await
        .unwrap_err();
    assert!(matches!(err, RespondError::OnlyReceiverCanRespond));
    let err = respond_request(&pool, A, &request_id, RespondAction::Accept)
        .await
        .unwrap_err();
    assert!(matches!(err, RespondError::OnlyReceiverCanRespond));
    let err = respond_request(&pool, B, &request_id, RespondAction::Cancel)
        .await
        .unwrap_err();
    assert!(matches!(err, RespondError::OnlySenderCanCancel));
    let err = respond_request(&pool, C, &request_id, RespondAction::Cancel)
        .await
        .unwrap_err();
    assert!(matches!(err, RespondError::OnlySenderCanCancel));
    let err = get_friend(&pool, B, A).await.unwrap_err();
    assert!(matches!(err, FriendDetailError::FriendshipNotFound));
    let err = get_friend(&pool, C, B).await.unwrap_err();
    assert!(matches!(err, FriendDetailError::FriendshipNotFound));
    let err = get_friend(&pool, A, "missing").await.unwrap_err();
    assert!(matches!(err, FriendDetailError::SystemNotFound));

    // B accepts; a second response is a closed-request error.
    let accepted = respond_request(&pool, B, &request_id, RespondAction::Accept).await?;
    assert_eq!(accepted.request_id, request_id);
    assert_eq!(accepted.action, "accept");
    assert_eq!(accepted.status, "accepted");
    let err = respond_request(&pool, B, &request_id, RespondAction::Accept)
        .await
        .unwrap_err();
    assert!(matches!(err, RespondError::AlreadyClosed));
    let err = respond_request(&pool, B, "missing", RespondAction::Accept)
        .await
        .unwrap_err();
    assert!(matches!(err, RespondError::NotFound));

    // Both sides list the friendship, with shares/front visibility applied.
    let a_list = list_friends(&pool, A).await?.expect("account exists");
    assert!(a_list.outgoing_requests.is_empty());
    assert_eq!(a_list.friends.len(), 1);
    let friend = &a_list.friends[0];
    assert_eq!(friend.id, B);
    assert_eq!(friend.name, "Beta");
    assert!(friend.connected_at.ends_with('Z'));
    assert_eq!(friend.shared_members.len(), 1);
    let shared = &friend.shared_members[0];
    assert_eq!(shared.id, "m-b1");
    assert_eq!(shared.pronouns.as_deref(), Some("she/her"));
    assert_eq!(shared.description.as_deref(), Some("bee desc"));
    assert_eq!(shared.color.as_deref(), Some("#112233"));
    assert_eq!(shared.role.as_deref(), Some("host"));
    assert_eq!(shared.tags, vec!["calm".to_string(), "bright".to_string()]);
    assert_eq!(shared.visibility, "profile");
    let front = friend.current_front.as_ref().expect("visible front");
    assert_eq!(front.started_at, "2026-01-02T03:04:05.000Z");
    assert_eq!(front.members.len(), 1);
    assert_eq!(front.members[0].id, "m-b1");

    let b_list = list_friends(&pool, B).await?.expect("account exists");
    assert_eq!(b_list.friends.len(), 1);
    assert_eq!(b_list.friends[0].id, A);
    assert!(b_list.friends[0].shared_members.is_empty()); // A's share is hidden
    assert!(b_list.friends[0].current_front.is_none());

    // Already connected is refused in both directions.
    let err = send_request(&pool, A, "b@example.test", None)
        .await
        .unwrap_err();
    assert!(matches!(err, SendError::AlreadyFriends));
    let err = send_request(&pool, B, "a@example.test", None)
        .await
        .unwrap_err();
    assert!(matches!(err, SendError::AlreadyFriends));

    // Detail view for A -> B carries the trimmed member/front projections.
    let detail = get_friend(&pool, A, B).await?;
    assert_eq!(detail.id, B);
    assert_eq!(detail.shared_members.len(), 1);
    assert_eq!(detail.shared_members[0].id, "m-b1");
    assert_eq!(detail.shared_members[0].name, "Bee");
    assert_eq!(
        detail.shared_members[0].avatar_url.as_deref(),
        Some("https://example.test/b.png")
    );
    let detail_front = detail.current_front.expect("visible front");
    assert_eq!(detail_front.members.len(), 1);
    assert_eq!(detail_front.members[0].id, "m-b1");
    assert_eq!(detail_front.members[0].color.as_deref(), Some("#112233"));

    // A third system cannot delete or view this friendship.
    assert!(!delete_friend(&pool, C, B).await?);
    let err = get_friend(&pool, C, A).await.unwrap_err();
    assert!(matches!(err, FriendDetailError::FriendshipNotFound));

    // Unfriending removes the friendship and both-direction shares.
    assert!(delete_friend(&pool, A, B).await?);
    assert!(!delete_friend(&pool, A, B).await?);
    let share_count: i64 = sqlx::query_scalar("SELECT count(*) FROM system_friend_member_shares")
        .fetch_one(&pool)
        .await?;
    assert_eq!(share_count, 0);
    assert!(
        list_friends(&pool, A)
            .await?
            .expect("account")
            .friends
            .is_empty()
    );
    assert!(
        list_friends(&pool, B)
            .await?
            .expect("account")
            .friends
            .is_empty()
    );
    let err = get_friend(&pool, A, B).await.unwrap_err();
    assert!(matches!(err, FriendDetailError::FriendshipNotFound));

    // Blocks refuse invites in both directions and hide the detail profile.
    sqlx::query(
        "INSERT INTO system_blocks (id, blocker_system_id, blocked_system_id, created_at)
         VALUES ('block-1', 'sys-c', 'sys-a', '2026-01-03 00:00:00')",
    )
    .execute(&pool)
    .await?;
    let err = send_request(&pool, A, "c@example.test", None)
        .await
        .unwrap_err();
    assert!(matches!(err, SendError::ReceiverBlockedYou));
    let err = send_request(&pool, C, "a@example.test", None)
        .await
        .unwrap_err();
    assert!(matches!(err, SendError::YouBlockedReceiver));
    let err = get_friend(&pool, A, C).await.unwrap_err();
    assert!(matches!(err, FriendDetailError::Blocked));
    sqlx::query("DELETE FROM system_blocks WHERE id = 'block-1'")
        .execute(&pool)
        .await?;

    // Mutual invites auto-accept: B -> A pending, then A -> B connects them.
    let (inverse_id, _) = match send_request(&pool, B, "a@example.test", None).await? {
        SendOutcome::Created { request_id, .. } => (request_id, ()),
        other => panic!("expected Created, got {other:?}"),
    };
    match send_request(&pool, A, "b@example.test", None).await? {
        SendOutcome::AutoAccepted { request_id, friend } => {
            assert_eq!(request_id, inverse_id);
            assert_eq!(friend.id, B);
        }
        other => panic!("expected AutoAccepted, got {other:?}"),
    }
    assert_eq!(
        list_friends(&pool, A)
            .await?
            .expect("account")
            .friends
            .len(),
        1
    );
    assert!(delete_friend(&pool, B, A).await?);

    // Decline closes a request; cancel is sender-only and closes it too.
    let (decline_id, _) = match send_request(&pool, A, "b@example.test", None).await? {
        SendOutcome::Created { request_id, .. } => (request_id, ()),
        other => panic!("expected Created, got {other:?}"),
    };
    let declined = respond_request(&pool, B, &decline_id, RespondAction::Decline).await?;
    assert_eq!(declined.status, "declined");
    assert!(
        list_friends(&pool, A)
            .await?
            .expect("account")
            .outgoing_requests
            .is_empty()
    );

    let (cancel_id, _) = match send_request(&pool, A, "b@example.test", None).await? {
        SendOutcome::Created { request_id, .. } => (request_id, ()),
        other => panic!("expected Created, got {other:?}"),
    };
    let canceled = respond_request(&pool, A, &cancel_id, RespondAction::Cancel).await?;
    assert_eq!(canceled.action, "cancel");
    assert_eq!(canceled.status, "canceled");

    Ok(())
}
