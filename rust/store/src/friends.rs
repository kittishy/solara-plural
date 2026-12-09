use crate::notification_stream::{StreamNotification, publish_notification};
use crate::sharing::{canonical_friend_pair, parse_stored_field_visibility};
use serde::Serialize;
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use std::collections::{HashMap, HashSet};
use thiserror::Error;
use uuid::Uuid;

/// Mirror `normalizeEmail` from `lib/friends.ts`.
pub fn normalize_email(value: &str) -> String {
    solara_domain::trim_js(value).to_lowercase()
}

const ISO_UTC: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountProfile {
    pub id: String,
    pub name: String,
    pub account_type: String,
    pub email: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MiniProfile {
    pub id: String,
    pub name: String,
    pub account_type: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedMember {
    pub id: String,
    pub name: String,
    pub pronouns: Option<String>,
    pub avatar_url: Option<String>,
    pub description: Option<String>,
    pub color: Option<String>,
    pub role: Option<String>,
    pub tags: Vec<String>,
    pub visibility: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrentFront {
    pub started_at: String,
    pub members: Vec<SharedMember>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendEntry {
    pub friendship_id: String,
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub account_type: String,
    pub avatar_mode: String,
    pub avatar_emoji: String,
    pub avatar_url: Option<String>,
    pub connected_at: String,
    pub shared_members: Vec<SharedMember>,
    pub current_front: Option<CurrentFront>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomingRequest {
    pub request_id: String,
    pub from: MiniProfile,
    pub message: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutgoingRequest {
    pub request_id: String,
    pub to: MiniProfile,
    pub message: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockEntry {
    pub block_id: String,
    pub system: MiniProfile,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Blocks {
    pub blocked_by_me: Vec<BlockEntry>,
    pub blocked_me: Vec<BlockEntry>,
}

// GET /api/friends response envelope data.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendsList {
    pub account: AccountProfile,
    pub friends: Vec<FriendEntry>,
    pub incoming_requests: Vec<IncomingRequest>,
    pub outgoing_requests: Vec<OutgoingRequest>,
    pub blocks: Blocks,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailSharedMember {
    pub id: String,
    pub name: String,
    pub pronouns: Option<String>,
    pub avatar_url: Option<String>,
    pub color: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailFrontMember {
    pub id: String,
    pub name: String,
    pub avatar_url: Option<String>,
    pub color: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailCurrentFront {
    pub members: Vec<DetailFrontMember>,
}

// GET /api/friends/{friendSystemId} response envelope data.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendDetail {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub account_type: String,
    pub avatar_mode: String,
    pub avatar_emoji: String,
    pub avatar_url: Option<String>,
    pub shared_members: Vec<DetailSharedMember>,
    pub current_front: Option<DetailCurrentFront>,
}

#[derive(Debug, Error)]
pub enum FriendDetailError {
    #[error("System not found.")]
    SystemNotFound,
    #[error("This profile is unavailable.")]
    Blocked,
    #[error("Friendship not found.")]
    FriendshipNotFound,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

#[derive(Debug, Error)]
pub enum SendError {
    #[error("We couldn't send an invite to that email right now.")]
    ReceiverNotFound,
    #[error("You cannot send a friend request to your own account.")]
    SelfRequest,
    #[error("You blocked this account. Unblock to send an invite.")]
    YouBlockedReceiver,
    #[error("This account is not available for invites right now.")]
    ReceiverBlockedYou,
    #[error("You are already connected as friends.")]
    AlreadyFriends,
    #[error("A request is already pending with this account.")]
    AlreadyPending,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RespondAction {
    Accept,
    Decline,
    Cancel,
}

impl RespondAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accept => "accept",
            Self::Decline => "decline",
            Self::Cancel => "cancel",
        }
    }

    fn next_status(self) -> &'static str {
        match self {
            Self::Accept => "accepted",
            Self::Decline => "declined",
            Self::Cancel => "canceled",
        }
    }
}

#[derive(Debug, Error)]
pub enum RespondError {
    #[error("Friend request not found.")]
    NotFound,
    #[error("This request is already closed.")]
    AlreadyClosed,
    #[error("Only the sender can cancel this request.")]
    OnlySenderCanCancel,
    #[error("Only the receiver can respond to this request.")]
    OnlyReceiverCanRespond,
    #[error("Cannot accept this request while either account is blocked.")]
    Blocked,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RespondOutcome {
    pub request_id: String,
    pub action: String,
    pub status: String,
}

#[derive(Debug)]
pub enum SendOutcome {
    AutoAccepted {
        request_id: String,
        friend: MiniProfile,
    },
    Created {
        request_id: String,
        created_at: String,
        to: MiniProfile,
    },
}

#[derive(FromRow)]
struct AccountRow {
    id: String,
    name: String,
    account_type: String,
    email: String,
}

#[derive(FromRow)]
struct FriendshipRow {
    id: String,
    system_a_id: String,
    system_b_id: String,
    created_at: String,
}

#[derive(FromRow)]
struct RequestRow {
    id: String,
    sender_system_id: String,
    receiver_system_id: String,
    message: Option<String>,
    created_at: String,
}

#[derive(FromRow)]
struct BlockRow {
    id: String,
    blocker_system_id: String,
    blocked_system_id: String,
    created_at: String,
}

#[derive(Clone, FromRow)]
struct ProfileRow {
    id: String,
    name: String,
    description: Option<String>,
    account_type: String,
    avatar_mode: String,
    avatar_emoji: String,
    avatar_url: Option<String>,
}

impl ProfileRow {
    fn mini(&self) -> MiniProfile {
        MiniProfile {
            id: self.id.clone(),
            name: self.name.clone(),
            account_type: self.account_type.clone(),
        }
    }
}

#[derive(FromRow)]
struct ShareRow {
    member_id: String,
    visibility: String,
    field_visibility: Option<String>,
}

#[derive(Clone, FromRow)]
struct MemberRow {
    id: String,
    system_id: String,
    name: String,
    pronouns: Option<String>,
    avatar_url: Option<String>,
    description: Option<String>,
    color: Option<String>,
    role: Option<String>,
    tags: Option<String>,
    is_archived: i32,
}

#[derive(Clone, FromRow)]
struct FrontRow {
    system_id: String,
    member_ids: String,
    started_at: String,
}

fn parse_member_ids(value: &str) -> Vec<String> {
    solara_domain::members::stored_tags(Some(value))
}

/// Inserts one notification row inside `tx` and returns its emit-time
/// stream snapshot. Callers collect the snapshot and publish it only
/// after `tx.commit()` succeeds, mirroring TS `createNotification`
/// (publish after the insert) without ever announcing a rolled-back row.
async fn insert_notification(
    tx: &mut Transaction<'_, Postgres>,
    recipient: &str,
    actor: &str,
    kind: &str,
    title: &str,
    body: &str,
    data: &str,
) -> Result<StreamNotification, sqlx::Error> {
    let id = Uuid::new_v4().simple().to_string();
    let created_at: String = sqlx::query_scalar(&format!(
        "INSERT INTO notifications (id, recipient_system_id, actor_system_id, type, title, body, data, read_at, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, NULL, now() AT TIME ZONE 'UTC')
         RETURNING to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC})"
    ))
    .bind(&id)
    .bind(recipient)
    .bind(actor)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(data)
    .fetch_one(&mut **tx)
    .await?;
    Ok(StreamNotification {
        id,
        notification_type: kind.to_owned(),
        title: title.to_owned(),
        body: body.to_owned(),
        created_at,
    })
}

async fn system_name(
    tx: &mut Transaction<'_, Postgres>,
    system_id: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT name FROM systems WHERE id = $1")
        .bind(system_id)
        .fetch_optional(&mut **tx)
        .await
}

async fn block_between(
    tx: &mut Transaction<'_, Postgres>,
    first: &str,
    second: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT blocker_system_id FROM system_blocks
         WHERE (blocker_system_id = $1 AND blocked_system_id = $2)
            OR (blocker_system_id = $2 AND blocked_system_id = $1)",
    )
    .bind(first)
    .bind(second)
    .fetch_optional(&mut **tx)
    .await
}

/// GET /api/friends. Returns `None` when the signed-in account row is gone.
pub async fn list_friends(
    pool: &PgPool,
    system_id: &str,
) -> Result<Option<FriendsList>, sqlx::Error> {
    let Some(account) = sqlx::query_as::<_, AccountRow>(
        "SELECT id, name, account_type, email FROM systems WHERE id = $1",
    )
    .bind(system_id)
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };

    let friendships: Vec<FriendshipRow> = sqlx::query_as(&format!(
        "SELECT id, system_a_id, system_b_id, to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at
         FROM system_friendships WHERE system_a_id = $1 OR system_b_id = $1 ORDER BY created_at DESC"
    ))
    .bind(system_id)
    .fetch_all(pool)
    .await?;
    let incoming_rows: Vec<RequestRow> = sqlx::query_as(&format!(
        "SELECT id, sender_system_id, receiver_system_id, message, to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at
         FROM system_friend_requests WHERE receiver_system_id = $1 AND status = 'pending' ORDER BY created_at DESC"
    ))
    .bind(system_id)
    .fetch_all(pool)
    .await?;
    let outgoing_rows: Vec<RequestRow> = sqlx::query_as(&format!(
        "SELECT id, sender_system_id, receiver_system_id, message, to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at
         FROM system_friend_requests WHERE sender_system_id = $1 AND status = 'pending' ORDER BY created_at DESC"
    ))
    .bind(system_id)
    .fetch_all(pool)
    .await?;
    let block_rows: Vec<BlockRow> = sqlx::query_as(&format!(
        "SELECT id, blocker_system_id, blocked_system_id, to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at
         FROM system_blocks WHERE blocker_system_id = $1 OR blocked_system_id = $1 ORDER BY created_at DESC"
    ))
    .bind(system_id)
    .fetch_all(pool)
    .await?;

    let mut related_ids: HashSet<String> = HashSet::new();
    let mut friend_ids: Vec<String> = Vec::new();
    for friendship in &friendships {
        let friend_id = if friendship.system_a_id == system_id {
            friendship.system_b_id.clone()
        } else {
            friendship.system_a_id.clone()
        };
        related_ids.insert(friend_id.clone());
        friend_ids.push(friend_id);
    }
    for request in &incoming_rows {
        related_ids.insert(request.sender_system_id.clone());
    }
    for request in &outgoing_rows {
        related_ids.insert(request.receiver_system_id.clone());
    }
    for block in &block_rows {
        related_ids.insert(if block.blocker_system_id == system_id {
            block.blocked_system_id.clone()
        } else {
            block.blocker_system_id.clone()
        });
    }

    let profiles: Vec<ProfileRow> = if related_ids.is_empty() {
        Vec::new()
    } else {
        let ids: Vec<String> = related_ids.iter().cloned().collect();
        sqlx::query_as(
            "SELECT id, name, description, account_type, avatar_mode, avatar_emoji, avatar_url
             FROM systems WHERE id = ANY($1)",
        )
        .bind(&ids)
        .fetch_all(pool)
        .await?
    };
    let profile_by_id: HashMap<String, ProfileRow> =
        profiles.into_iter().map(|p| (p.id.clone(), p)).collect();

    let (share_rows, member_rows, front_rows) = if friend_ids.is_empty() {
        (Vec::new(), Vec::new(), Vec::new())
    } else {
        let shares: Vec<ShareRow> = sqlx::query_as(
            "SELECT member_id, visibility, field_visibility
             FROM system_friend_member_shares
             WHERE owner_system_id = ANY($1) AND friend_system_id = $2",
        )
        .bind(&friend_ids)
        .bind(system_id)
        .fetch_all(pool)
        .await?;
        let members: Vec<MemberRow> = sqlx::query_as(
            "SELECT id, system_id, name, pronouns, avatar_url, description, color, role, tags, is_archived
             FROM members WHERE system_id = ANY($1) ORDER BY name ASC, id ASC",
        )
        .bind(&friend_ids)
        .fetch_all(pool)
        .await?;
        let fronts: Vec<FrontRow> = sqlx::query_as(&format!(
            "SELECT system_id, member_ids, to_char(started_at AT TIME ZONE 'UTC', {ISO_UTC}) AS started_at
             FROM front_entries WHERE system_id = ANY($1) AND ended_at IS NULL"
        ))
        .bind(&friend_ids)
        .fetch_all(pool)
        .await?;
        (shares, members, fronts)
    };

    let share_by_member: HashMap<String, ShareRow> = share_rows
        .into_iter()
        .map(|s| (s.member_id.clone(), s))
        .collect();
    let mut shared_by_friend: HashMap<String, Vec<SharedMember>> = HashMap::new();
    let mut visible_ids_by_friend: HashMap<String, HashSet<String>> = HashMap::new();
    for member in &member_rows {
        if member.is_archived == 1 {
            continue;
        }
        let Some(share) = share_by_member.get(&member.id) else {
            continue;
        };
        if share.visibility == "hidden" {
            continue;
        }
        let fields =
            parse_stored_field_visibility(share.field_visibility.as_deref(), &share.visibility);
        let visible = SharedMember {
            id: member.id.clone(),
            name: member.name.clone(),
            pronouns: fields.pronouns.then(|| member.pronouns.clone()).flatten(),
            avatar_url: fields
                .avatar_url
                .then(|| member.avatar_url.clone())
                .flatten(),
            description: fields
                .description
                .then(|| member.description.clone())
                .flatten(),
            color: fields.color.then(|| member.color.clone()).flatten(),
            role: fields.role.then(|| member.role.clone()).flatten(),
            tags: if fields.tags {
                solara_domain::members::stored_tags(member.tags.as_deref())
            } else {
                Vec::new()
            },
            visibility: share.visibility.clone(),
        };
        shared_by_friend
            .entry(member.system_id.clone())
            .or_default()
            .push(visible);
        visible_ids_by_friend
            .entry(member.system_id.clone())
            .or_default()
            .insert(member.id.clone());
    }
    let front_by_friend: HashMap<String, FrontRow> = front_rows
        .into_iter()
        .map(|f| (f.system_id.clone(), f))
        .collect();

    let friends: Vec<FriendEntry> = friendships
        .iter()
        .filter_map(|friendship| {
            let friend_id = if friendship.system_a_id == system_id {
                &friendship.system_b_id
            } else {
                &friendship.system_a_id
            };
            let profile = profile_by_id.get(friend_id)?;
            let shared = shared_by_friend.get(friend_id).cloned().unwrap_or_default();
            let current_front = front_by_friend.get(friend_id).and_then(|front| {
                let visible_ids = visible_ids_by_friend
                    .get(friend_id)
                    .cloned()
                    .unwrap_or_default();
                let front_ids: HashSet<String> = parse_member_ids(&front.member_ids)
                    .into_iter()
                    .filter(|id| visible_ids.contains(id))
                    .collect();
                let members: Vec<SharedMember> = shared
                    .iter()
                    .filter(|member| front_ids.contains(&member.id))
                    .cloned()
                    .collect();
                (!members.is_empty()).then(|| CurrentFront {
                    started_at: front.started_at.clone(),
                    members,
                })
            });
            Some(FriendEntry {
                friendship_id: friendship.id.clone(),
                id: profile.id.clone(),
                name: profile.name.clone(),
                description: profile.description.clone(),
                account_type: profile.account_type.clone(),
                avatar_mode: profile.avatar_mode.clone(),
                avatar_emoji: profile.avatar_emoji.clone(),
                avatar_url: profile.avatar_url.clone(),
                connected_at: friendship.created_at.clone(),
                shared_members: shared,
                current_front,
            })
        })
        .collect();

    let incoming: Vec<IncomingRequest> = incoming_rows
        .iter()
        .filter_map(|request| {
            let from = profile_by_id.get(&request.sender_system_id)?;
            Some(IncomingRequest {
                request_id: request.id.clone(),
                from: from.mini(),
                message: request.message.clone(),
                created_at: request.created_at.clone(),
            })
        })
        .collect();
    let outgoing: Vec<OutgoingRequest> = outgoing_rows
        .iter()
        .filter_map(|request| {
            let to = profile_by_id.get(&request.receiver_system_id)?;
            Some(OutgoingRequest {
                request_id: request.id.clone(),
                to: to.mini(),
                message: request.message.clone(),
                created_at: request.created_at.clone(),
            })
        })
        .collect();
    let blocked_by_me: Vec<BlockEntry> = block_rows
        .iter()
        .filter(|block| block.blocker_system_id == system_id)
        .filter_map(|block| {
            let profile = profile_by_id.get(&block.blocked_system_id)?;
            Some(BlockEntry {
                block_id: block.id.clone(),
                system: profile.mini(),
                created_at: block.created_at.clone(),
            })
        })
        .collect();
    let blocked_me: Vec<BlockEntry> = block_rows
        .iter()
        .filter(|block| block.blocked_system_id == system_id)
        .filter_map(|block| {
            let profile = profile_by_id.get(&block.blocker_system_id)?;
            Some(BlockEntry {
                block_id: block.id.clone(),
                system: profile.mini(),
                created_at: block.created_at.clone(),
            })
        })
        .collect();

    Ok(Some(FriendsList {
        account: AccountProfile {
            id: account.id,
            name: account.name,
            account_type: account.account_type,
            email: account.email,
        },
        friends,
        incoming_requests: incoming,
        outgoing_requests: outgoing,
        blocks: Blocks {
            blocked_by_me,
            blocked_me,
        },
    }))
}

/// GET /api/friends/{friendSystemId}. Checks run in TS order: profile
/// existence, then block, then friendship existence.
pub async fn get_friend(
    pool: &PgPool,
    system_id: &str,
    friend_system_id: &str,
) -> Result<FriendDetail, FriendDetailError> {
    let (system_a, system_b) = canonical_friend_pair(system_id, friend_system_id);
    let profile: Option<ProfileRow> = sqlx::query_as(
        "SELECT id, name, description, account_type, avatar_mode, avatar_emoji, avatar_url
         FROM systems WHERE id = $1",
    )
    .bind(friend_system_id)
    .fetch_optional(pool)
    .await?;
    let blocked: Option<String> = sqlx::query_scalar(
        "SELECT id FROM system_blocks
         WHERE (blocker_system_id = $1 AND blocked_system_id = $2)
            OR (blocker_system_id = $2 AND blocked_system_id = $1)",
    )
    .bind(system_id)
    .bind(friend_system_id)
    .fetch_optional(pool)
    .await?;
    let friendship: Option<String> = sqlx::query_scalar(
        "SELECT id FROM system_friendships WHERE system_a_id = $1 AND system_b_id = $2",
    )
    .bind(system_a)
    .bind(system_b)
    .fetch_optional(pool)
    .await?;

    let Some(profile) = profile else {
        return Err(FriendDetailError::SystemNotFound);
    };
    if blocked.is_some() {
        return Err(FriendDetailError::Blocked);
    }
    if friendship.is_none() {
        return Err(FriendDetailError::FriendshipNotFound);
    }

    let share_rows: Vec<ShareRow> = sqlx::query_as(
        "SELECT member_id, visibility, field_visibility
         FROM system_friend_member_shares
         WHERE owner_system_id = $1 AND friend_system_id = $2",
    )
    .bind(friend_system_id)
    .bind(system_id)
    .fetch_all(pool)
    .await?;
    let members: Vec<MemberRow> = sqlx::query_as(
        "SELECT id, system_id, name, pronouns, avatar_url, description, color, role, tags, is_archived
         FROM members WHERE system_id = $1 ORDER BY name ASC, id ASC",
    )
    .bind(friend_system_id)
    .fetch_all(pool)
    .await?;
    let front: Option<FrontRow> = sqlx::query_as(&format!(
        "SELECT system_id, member_ids, to_char(started_at AT TIME ZONE 'UTC', {ISO_UTC}) AS started_at
         FROM front_entries WHERE system_id = $1 AND ended_at IS NULL"
    ))
    .bind(friend_system_id)
    .fetch_optional(pool)
    .await?;

    let share_by_member: HashMap<String, ShareRow> = share_rows
        .into_iter()
        .map(|s| (s.member_id.clone(), s))
        .collect();
    let mut shared_members: Vec<DetailSharedMember> = Vec::new();
    let mut visible_ids: HashSet<String> = HashSet::new();
    for member in &members {
        if member.is_archived == 1 {
            continue;
        }
        let Some(share) = share_by_member.get(&member.id) else {
            continue;
        };
        if share.visibility == "hidden" {
            continue;
        }
        let fields =
            parse_stored_field_visibility(share.field_visibility.as_deref(), &share.visibility);
        shared_members.push(DetailSharedMember {
            id: member.id.clone(),
            name: member.name.clone(),
            pronouns: fields.pronouns.then(|| member.pronouns.clone()).flatten(),
            avatar_url: fields
                .avatar_url
                .then(|| member.avatar_url.clone())
                .flatten(),
            color: fields.color.then(|| member.color.clone()).flatten(),
        });
        visible_ids.insert(member.id.clone());
    }

    let current_front = front.and_then(|front| {
        let by_id: HashMap<String, DetailSharedMember> = shared_members
            .iter()
            .map(|m| (m.id.clone(), m.clone()))
            .collect();
        let members: Vec<DetailFrontMember> = parse_member_ids(&front.member_ids)
            .into_iter()
            .filter(|id| visible_ids.contains(id))
            .filter_map(|id| by_id.get(&id))
            .map(|member| DetailFrontMember {
                id: member.id.clone(),
                name: member.name.clone(),
                avatar_url: member.avatar_url.clone(),
                color: member.color.clone(),
            })
            .collect();
        (!members.is_empty()).then_some(DetailCurrentFront { members })
    });

    Ok(FriendDetail {
        id: profile.id,
        name: profile.name,
        description: profile.description,
        account_type: profile.account_type,
        avatar_mode: profile.avatar_mode,
        avatar_emoji: profile.avatar_emoji,
        avatar_url: profile.avatar_url,
        shared_members,
        current_front,
    })
}

#[derive(FromRow)]
struct ReceiverRow {
    id: String,
    name: String,
    account_type: String,
}

/// POST /api/friends. `email` must already be normalized (see
/// [`normalize_email`]); `message` must already be trimmed/sliced or null.
pub async fn send_request(
    pool: &PgPool,
    sender_system_id: &str,
    email: &str,
    message: Option<&str>,
) -> Result<SendOutcome, SendError> {
    let mut tx = pool.begin().await?;
    let receiver: Option<ReceiverRow> =
        sqlx::query_as("SELECT id, name, account_type FROM systems WHERE email = $1")
            .bind(email)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(receiver) = receiver else {
        return Err(SendError::ReceiverNotFound);
    };
    if receiver.id == sender_system_id {
        return Err(SendError::SelfRequest);
    }
    if let Some(blocker) = block_between(&mut tx, sender_system_id, &receiver.id).await? {
        return Err(if blocker == sender_system_id {
            SendError::YouBlockedReceiver
        } else {
            SendError::ReceiverBlockedYou
        });
    }

    let (system_a, system_b) = canonical_friend_pair(sender_system_id, &receiver.id);
    let friendship: Option<String> = sqlx::query_scalar(
        "SELECT id FROM system_friendships WHERE system_a_id = $1 AND system_b_id = $2",
    )
    .bind(system_a)
    .bind(system_b)
    .fetch_optional(&mut *tx)
    .await?;
    if friendship.is_some() {
        return Err(SendError::AlreadyFriends);
    }

    let inverse_pending: Option<String> = sqlx::query_scalar(
        "SELECT id FROM system_friend_requests
         WHERE sender_system_id = $1 AND receiver_system_id = $2 AND status = 'pending'",
    )
    .bind(&receiver.id)
    .bind(sender_system_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(request_id) = inverse_pending {
        sqlx::query(
            "UPDATE system_friend_requests
             SET status = 'accepted', responded_at = now() AT TIME ZONE 'UTC'
             WHERE id = $1 AND status = 'pending'",
        )
        .bind(&request_id)
        .execute(&mut *tx)
        .await?;
        let friendship_id = Uuid::new_v4().simple().to_string();
        sqlx::query(
            "INSERT INTO system_friendships (id, system_a_id, system_b_id, created_at)
             VALUES ($1, $2, $3, now() AT TIME ZONE 'UTC') ON CONFLICT DO NOTHING",
        )
        .bind(&friendship_id)
        .bind(system_a)
        .bind(system_b)
        .execute(&mut *tx)
        .await?;

        let sender_name = system_name(&mut tx, sender_system_id).await?;
        let sender_display = sender_name.as_deref().unwrap_or("Someone");
        let to_receiver = insert_notification(
            &mut tx,
            &receiver.id,
            sender_system_id,
            "friend_request_accepted",
            "New friend connection",
            &format!("{sender_display} accepted your friend request."),
            &serde_json::json!({"friendSystemId": sender_system_id}).to_string(),
        )
        .await?;
        let to_sender = insert_notification(
            &mut tx,
            sender_system_id,
            &receiver.id,
            "friend_request_accepted",
            "New friend connection",
            &format!("You and {} are now connected as friends.", receiver.name),
            &serde_json::json!({"friendSystemId": receiver.id}).to_string(),
        )
        .await?;
        tx.commit().await?;
        publish_notification(&receiver.id, to_receiver);
        publish_notification(sender_system_id, to_sender);
        return Ok(SendOutcome::AutoAccepted {
            request_id,
            friend: MiniProfile {
                id: receiver.id.clone(),
                name: receiver.name.clone(),
                account_type: receiver.account_type.clone(),
            },
        });
    }

    let existing_pending: Option<String> = sqlx::query_scalar(
        "SELECT id FROM system_friend_requests
         WHERE sender_system_id = $1 AND receiver_system_id = $2 AND status = 'pending'",
    )
    .bind(sender_system_id)
    .bind(&receiver.id)
    .fetch_optional(&mut *tx)
    .await?;
    if existing_pending.is_some() {
        return Err(SendError::AlreadyPending);
    }

    let request_id = Uuid::new_v4().simple().to_string();
    let created_at: String = sqlx::query_scalar(&format!(
        "INSERT INTO system_friend_requests (id, sender_system_id, receiver_system_id, status, message, created_at, responded_at)
         VALUES ($1, $2, $3, 'pending', $4, now() AT TIME ZONE 'UTC', NULL)
         RETURNING to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC})"
    ))
    .bind(&request_id)
    .bind(sender_system_id)
    .bind(&receiver.id)
    .bind(message)
    .fetch_one(&mut *tx)
    .await?;

    let sender_name = system_name(&mut tx, sender_system_id).await?;
    let sender_display = sender_name.as_deref().unwrap_or("Someone");
    let body = match message {
        Some(text) => format!("{sender_display} wants to connect: \"{text}\""),
        None => format!("{sender_display} sent you a friend request."),
    };
    let notification = insert_notification(
        &mut tx,
        &receiver.id,
        sender_system_id,
        "friend_request_received",
        "New friend request",
        &body,
        &serde_json::json!({"requestId": request_id}).to_string(),
    )
    .await?;
    tx.commit().await?;
    publish_notification(&receiver.id, notification);

    Ok(SendOutcome::Created {
        request_id,
        created_at,
        to: MiniProfile {
            id: receiver.id,
            name: receiver.name,
            account_type: receiver.account_type,
        },
    })
}

#[derive(FromRow)]
struct RespondRow {
    sender_system_id: String,
    receiver_system_id: String,
    status: String,
}

/// POST /api/friends/requests/{id} with `accept` / `decline` / `cancel`.
pub async fn respond_request(
    pool: &PgPool,
    system_id: &str,
    request_id: &str,
    action: RespondAction,
) -> Result<RespondOutcome, RespondError> {
    let mut tx = pool.begin().await?;
    let request: Option<RespondRow> = sqlx::query_as(
        "SELECT sender_system_id, receiver_system_id, status
         FROM system_friend_requests WHERE id = $1 FOR UPDATE",
    )
    .bind(request_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(request) = request else {
        return Err(RespondError::NotFound);
    };
    if request.status != "pending" {
        return Err(RespondError::AlreadyClosed);
    }
    let is_receiver = request.receiver_system_id == system_id;
    let is_sender = request.sender_system_id == system_id;
    if action == RespondAction::Cancel && !is_sender {
        return Err(RespondError::OnlySenderCanCancel);
    }
    if matches!(action, RespondAction::Accept | RespondAction::Decline) && !is_receiver {
        return Err(RespondError::OnlyReceiverCanRespond);
    }
    if action == RespondAction::Accept
        && block_between(
            &mut tx,
            &request.sender_system_id,
            &request.receiver_system_id,
        )
        .await?
        .is_some()
    {
        return Err(RespondError::Blocked);
    }

    let next_status = action.next_status();
    let updated = sqlx::query(
        "UPDATE system_friend_requests
         SET status = $2, responded_at = now() AT TIME ZONE 'UTC'
         WHERE id = $1 AND status = 'pending'",
    )
    .bind(request_id)
    .bind(next_status)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(RespondError::AlreadyClosed);
    }

    if action == RespondAction::Accept {
        let (system_a, system_b) =
            canonical_friend_pair(&request.sender_system_id, &request.receiver_system_id);
        let friendship_id = Uuid::new_v4().simple().to_string();
        sqlx::query(
            "INSERT INTO system_friendships (id, system_a_id, system_b_id, created_at)
             VALUES ($1, $2, $3, now() AT TIME ZONE 'UTC') ON CONFLICT DO NOTHING",
        )
        .bind(&friendship_id)
        .bind(system_a)
        .bind(system_b)
        .execute(&mut *tx)
        .await?;
    }

    let responder_name = system_name(&mut tx, system_id).await?;
    let responder_display = responder_name.as_deref().unwrap_or("Someone");
    let pending = match action {
        RespondAction::Accept => Some(
            insert_notification(
                &mut tx,
                &request.sender_system_id,
                system_id,
                "friend_request_accepted",
                "Friend request accepted",
                &format!(
                    "{responder_display} accepted your friend request. You are now connected!"
                ),
                &serde_json::json!({"friendSystemId": system_id}).to_string(),
            )
            .await?,
        ),
        RespondAction::Decline => Some(
            insert_notification(
                &mut tx,
                &request.sender_system_id,
                system_id,
                "friend_request_declined",
                "Friend request declined",
                &format!("{responder_display} declined your friend request."),
                "{}",
            )
            .await?,
        ),
        RespondAction::Cancel => None,
    };
    tx.commit().await?;
    if let Some(notification) = pending {
        publish_notification(&request.sender_system_id, notification);
    }

    Ok(RespondOutcome {
        request_id: request_id.to_owned(),
        action: action.as_str().to_owned(),
        status: next_status.to_owned(),
    })
}

/// DELETE /api/friends/{friendSystemId}: removes the canonical friendship
/// and any member shares in either direction. `false` when no friendship
/// existed for the pair.
pub async fn delete_friend(
    pool: &PgPool,
    system_id: &str,
    friend_system_id: &str,
) -> Result<bool, sqlx::Error> {
    let (system_a, system_b) = canonical_friend_pair(system_id, friend_system_id);
    let mut tx = pool.begin().await?;
    let deleted =
        sqlx::query("DELETE FROM system_friendships WHERE system_a_id = $1 AND system_b_id = $2")
            .bind(system_a)
            .bind(system_b)
            .execute(&mut *tx)
            .await?;
    if deleted.rows_affected() == 0 {
        return Ok(false);
    }
    sqlx::query(
        "DELETE FROM system_friend_member_shares
         WHERE (owner_system_id = $1 AND friend_system_id = $2)
            OR (owner_system_id = $2 AND friend_system_id = $1)",
    )
    .bind(system_id)
    .bind(friend_system_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}
