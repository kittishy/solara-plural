use serde::Serialize;
use sqlx::{FromRow, PgPool};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Mutex, OnceLock},
};
use tokio::sync::broadcast;
use uuid::Uuid;

/// Lifetime of an SSE token, mirroring `setExpirationTime('30m')` in
/// `app/api/sse-token/route.ts`.
pub const TOKEN_TTL_MINUTES: i64 = 30;

/// One notification as delivered on the stream. Field order and names
/// mirror the TS snapshot built in `lib/notifications/create-notification.ts`
/// and by the DB poll in `app/api/notifications/stream/route.ts`:
/// `{ id, type, title, body, createdAt }` with `createdAt` as ISO-8601 UTC.
/// This is the emit-time snapshot; unlike the in-app list, stream payloads
/// are never recomputed from the live front.
#[derive(Debug, Clone, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamNotification {
    pub id: String,
    #[serde(rename = "type")]
    #[sqlx(rename = "type")]
    pub notification_type: String,
    pub title: String,
    pub body: String,
    pub created_at: String,
}

const ISO_UTC: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";

// --- In-process broker (mirrors lib/notifications/realtime-broker.ts) ---
//
// The registry lives in the store crate, not the server: notification
// rows are created by store code (front changes, friend requests,
// admin announcements), and store cannot depend on server. The server's
// SSE handler subscribes from here instead. Same process-local,
// non-persisted semantics as TS: the DB poll is the safety net for
// cross-instance events.

/// Per-system broadcast capacity. TS delivers to listeners synchronously
/// with no queue; a lagging subscriber drops overflow and the DB poll
/// redelivers by id cursor.
const BROADCAST_CAPACITY: usize = 64;

type Brokers = Mutex<HashMap<String, broadcast::Sender<StreamNotification>>>;

static BROKERS: OnceLock<Brokers> = OnceLock::new();

fn brokers() -> &'static Brokers {
    BROKERS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Subscribes to new notifications for one system; only events published
/// for `system_id` are received. Mirrors TS `subscribeToNotifications`.
pub fn subscribe_to_notifications(system_id: &str) -> broadcast::Receiver<StreamNotification> {
    let mut map = brokers()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    map.entry(system_id.to_owned())
        .or_insert_with(|| broadcast::channel(BROADCAST_CAPACITY).0)
        .subscribe()
}

/// Publishes one emit-time snapshot to every current subscriber of
/// `system_id` — and no one else. Mirrors TS `publishNotification`:
/// called after the row insert commits, fire-and-forget, so a publish
/// failure (no listeners, all gone, poisoned lock) never fails the
/// mutation that created the notification. Publishing to a system with
/// no subscribers drops the event; nothing is retained for later
/// subscribers (the DB poll covers those).
pub fn publish_notification(system_id: &str, notification: StreamNotification) {
    let sender = {
        let mut map = brokers()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match map.get(system_id) {
            // TS deletes a system's entry once its set empties; prune
            // lazily here when nobody is listening.
            Some(sender) if sender.receiver_count() == 0 => {
                map.remove(system_id);
                None
            }
            Some(sender) => Some(sender.clone()),
            None => None,
        }
    };
    if let Some(sender) = sender {
        let _ = sender.send(notification);
    }
}

/// Current UTC time in the same ISO format used for `created_at`
/// (`YYYY-MM-DDTHH24:MI:SS.MS"Z"`), so stream cursors compare correctly
/// as plain strings.
pub async fn utc_now_iso(pool: &PgPool) -> Result<String, sqlx::Error> {
    sqlx::query_scalar(&format!(
        "SELECT to_char(now() AT TIME ZONE 'UTC', {ISO_UTC})"
    ))
    .fetch_one(pool)
    .await
}

/// Notifications for one recipient created after `since` (ISO UTC, as
/// produced by `utc_now_iso` or a previous row), oldest first, capped at
/// `limit`. Mirrors the TS stream poll: recipient-scoped,
/// `createdAt > lastSentAt`, ascending, `limit(20)` at the call site.
/// The `id ASC` tie-break only orders rows sharing one timestamp.
pub async fn list_since(
    pool: &PgPool,
    recipient_system_id: &str,
    since: &str,
    limit: i64,
) -> Result<Vec<StreamNotification>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT id, type, title, body,
                to_char(created_at AT TIME ZONE 'UTC', {ISO_UTC}) AS created_at
         FROM notifications
         WHERE recipient_system_id = $1 AND created_at > $2::timestamp
         ORDER BY created_at ASC, id ASC LIMIT $3"
    ))
    .bind(recipient_system_id)
    .bind(since)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// Issues an opaque SSE token for one system, valid for
/// [`TOKEN_TTL_MINUTES`] minutes.
///
/// TS parity note: `app/api/sse-token/route.ts` issues a stateless HS256
/// JWT (`{ systemId }`, 30m) for an external `SSE_URL`; no in-repo consumer
/// validates it and the in-repo stream route authenticates by session
/// instead. This DB-backed form mirrors that lifetime and scope exactly
/// (system-only, reusable until expiry — a JWT is not single-use either,
/// and EventSource reconnects reuse it) while allowing expiry/revocation
/// on the database clock. Only the SHA-256 hash is stored; the raw token
/// is returned once.
///
/// Requires table `notification_sse_tokens (token_hash text PRIMARY KEY,
/// system_id text NOT NULL, expires_at timestamptz NOT NULL,
/// created_at timestamptz NOT NULL)`, which does not exist in the TS
/// schema yet — the migration is a separate, orchestrator-owned step.
pub async fn create_token(pool: &PgPool, system_id: &str) -> Result<String, sqlx::Error> {
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO notification_sse_tokens (token_hash, system_id, expires_at, created_at)
         VALUES ($1, $2, now() + $3::interval, now())",
    )
    .bind(hash_token(&token))
    .bind(system_id)
    .bind(format!("{TOKEN_TTL_MINUTES} minutes"))
    .execute(pool)
    .await?;
    Ok(token)
}

/// Resolves a still-valid SSE token to its system id, or `None` when the
/// token is unknown or expired. Validation does not consume the token:
/// it stays reusable until expiry, like the TS JWT.
pub async fn validate_token(pool: &PgPool, token: &str) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT system_id FROM notification_sse_tokens
         WHERE token_hash = $1 AND expires_at > now()",
    )
    .bind(hash_token(token))
    .fetch_optional(pool)
    .await
}

/// Whether `token` is currently valid *for that specific system*; a token
/// minted for another system is refused even though it is unexpired.
pub async fn validate_token_for_system(
    pool: &PgPool,
    token: &str,
    system_id: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS(
             SELECT 1 FROM notification_sse_tokens
             WHERE token_hash = $1 AND system_id = $2 AND expires_at > now()
         )",
    )
    .bind(hash_token(token))
    .bind(system_id)
    .fetch_one(pool)
    .await
}

/// Deletes expired token rows; returns how many were removed. DB-backed
/// tokens accumulate rows (unlike the stateless TS JWT), so callers are
/// expected to run this periodically.
pub async fn delete_expired_tokens(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let result = sqlx::query("DELETE FROM notification_sse_tokens WHERE expires_at <= now()")
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

/// Hex-encoded SHA-256 of a raw token. Kept dependency-free (the store
/// crate has no `sha2` dependency) and covered by the standard test
/// vectors in this module.
pub fn hash_token(token: &str) -> String {
    let digest = sha256_digest(token.as_bytes());
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256_digest(input: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut msg = input.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            *word = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Dedupe set for one stream connection, mirroring the TS handler:
/// ids already sent are skipped, and once more than 500 ids are tracked
/// the 100 oldest are dropped.
pub struct SeenIds {
    set: HashSet<String>,
    order: VecDeque<String>,
}

impl SeenIds {
    /// Upper bound from the TS stream handler.
    pub const CAPACITY: usize = 500;
    /// How many oldest ids a trim drops, from the TS handler.
    pub const TRIM: usize = 100;

    pub fn new() -> Self {
        Self {
            set: HashSet::new(),
            order: VecDeque::new(),
        }
    }

    /// Records `id`; returns `true` when it was not already seen.
    pub fn mark_new(&mut self, id: &str) -> bool {
        if self.set.contains(id) {
            return false;
        }
        self.set.insert(id.to_owned());
        self.order.push_back(id.to_owned());
        if self.set.len() > Self::CAPACITY {
            for _ in 0..Self::TRIM {
                match self.order.pop_front() {
                    Some(oldest) => {
                        self.set.remove(&oldest);
                    }
                    None => break,
                }
            }
        }
        true
    }
}

impl Default for SeenIds {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_standard_vectors() {
        assert_eq!(
            hash_token(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hash_token("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hash_token("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn seen_ids_dedupes_and_trims_oldest() {
        let mut seen = SeenIds::new();
        assert!(seen.mark_new("a"));
        assert!(!seen.mark_new("a"));
        for i in 0..501 {
            assert!(seen.mark_new(&format!("id-{i}")));
        }
        // The trim dropped the 100 oldest (a, id-0 .. id-98).
        assert!(seen.mark_new("a"));
        assert!(!seen.mark_new("id-500"));
    }

    fn sample_notification(id: &str) -> StreamNotification {
        StreamNotification {
            id: id.to_owned(),
            notification_type: "friend_front_changed".to_owned(),
            title: "Title".to_owned(),
            body: "Body".to_owned(),
            created_at: "2026-01-01T10:00:00.000Z".to_owned(),
        }
    }

    fn unique_system(label: &str) -> String {
        format!("broker-test-{label}-{}", Uuid::new_v4().simple())
    }

    #[test]
    fn broker_publish_reaches_only_the_target_system() {
        let system_a = unique_system("a");
        let system_b = unique_system("b");
        let mut rx_a = subscribe_to_notifications(&system_a);
        let mut rx_b = subscribe_to_notifications(&system_b);

        publish_notification(&system_a, sample_notification("n-a"));

        let received = rx_a.try_recv().expect("subscriber of A receives");
        assert_eq!(received.id, "n-a");
        assert_eq!(received.notification_type, "friend_front_changed");
        assert_eq!(received.created_at, "2026-01-01T10:00:00.000Z");
        assert_eq!(
            rx_b.try_recv().unwrap_err(),
            broadcast::error::TryRecvError::Empty,
            "subscriber of B must not receive A's event"
        );

        publish_notification(&system_b, sample_notification("n-b"));
        assert_eq!(rx_b.try_recv().expect("subscriber of B receives").id, "n-b");
        assert_eq!(
            rx_a.try_recv().unwrap_err(),
            broadcast::error::TryRecvError::Empty,
            "subscriber of A must not receive B's event"
        );
    }

    #[test]
    fn broker_publish_reaches_every_subscriber_of_the_same_system() {
        let system = unique_system("shared");
        let mut rx_first = subscribe_to_notifications(&system);
        let mut rx_second = subscribe_to_notifications(&system);

        publish_notification(&system, sample_notification("n-shared"));

        assert_eq!(rx_first.try_recv().expect("first gets it").id, "n-shared");
        assert_eq!(rx_second.try_recv().expect("second gets it").id, "n-shared");
    }

    #[test]
    fn broker_publish_without_subscribers_is_dropped_not_replayed() {
        let system = unique_system("nobody");
        publish_notification(&system, sample_notification("n-lost"));

        let mut rx = subscribe_to_notifications(&system);
        assert_eq!(
            rx.try_recv().unwrap_err(),
            broadcast::error::TryRecvError::Empty,
            "an event published before subscribe is not replayed"
        );
    }
}
