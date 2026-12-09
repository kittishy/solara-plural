//! `GET /api/notifications/stream` — SSE stream of new notifications for
//! one system, mirroring `app/api/notifications/stream/route.ts`.
//!
//! Delivery is two-layer, exactly like TS:
//!   1. An in-process broadcast broker (below) fires instantly on the
//!      instance that published the notification — same semantics as
//!      `lib/notifications/realtime-broker.ts`: only subscribers of the
//!      recipient system receive an event, and one bad/slow consumer
//!      never blocks the others. Publishing is not persisted; the broker
//!      is process-local memory, as in TS.
//!   2. A 30-second DB poll (`list_since`) catches notifications created
//!      elsewhere, deduped by id against broker deliveries.
//!
//! Framing mirrors TS: an initial `retry: 1000`, a `ready` event with
//! `{}`, `notification` events carrying the emit-time snapshot
//! `{ id, type, title, body, createdAt }`, `: heartbeat` comments every
//! 25s (via axum keep-alive), and a 55s auto-close so the client
//! reconnects before any function-duration cap (TS parity).
//!
//! Auth: the TS stream route authenticates by session cookie
//! (`getSystemId()`), and the in-repo client opens `EventSource` with
//! credentials and no token, so cookie auth is the primary path here too
//! (`auth_http::identity`). As an additive alternative matching the
//! brief's SSE-token model, a token minted by
//! `solara_store::notification_stream::create_token` is also accepted
//! (`?token=` or `Authorization: Bearer`), scoped to its minting system;
//! if a valid cookie session for a *different* system accompanies a
//! token, the request is refused. A presented-but-invalid token is
//! refused rather than silently falling back to the cookie.

use crate::auth_http::identity;
use axum::{
    Router,
    extract::{Query, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::get,
};
use serde::Deserialize;
use solara_store::notification_stream::{
    SeenIds, StreamNotification, list_since, utc_now_iso, validate_token,
};
use sqlx::PgPool;
use std::{
    collections::HashMap,
    convert::Infallible,
    pin::Pin,
    sync::{Mutex, OnceLock},
    task::{Context, Poll},
    time::Duration,
};
use tokio::sync::{broadcast, mpsc};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/notifications/stream", get(stream_notifications))
}

/// TS `POLL_INTERVAL_MS`: coarse on purpose — each open stream is one
/// long-lived connection, and push remains the instant path.
const POLL_INTERVAL: Duration = Duration::from_secs(30);
/// TS `HEARTBEAT_INTERVAL_MS`.
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(25);
/// TS auto-close at 55s (ahead of Vercel's 60s function cap); the client
/// `EventSource` reconnects automatically.
const AUTO_CLOSE: Duration = Duration::from_secs(55);
/// TS DB poll `.limit(20)`.
const POLL_LIMIT: i64 = 20;
/// Per-system broadcast capacity. TS delivers to listeners synchronously
/// with no queue; a lagging Rust subscriber drops overflow and the DB
/// poll is the safety net, exactly as for cross-instance TS events.
const BROADCAST_CAPACITY: usize = 64;
/// Producer-to-body channel capacity; awaiting send applies backpressure
/// instead of buffering an unbounded backlog for a slow client.
const EVENT_CHANNEL_CAPACITY: usize = 32;

/// Mirrors `shouldOpenSseStream` in `lib/notifications/sse-gate.ts`:
/// never inside the Capacitor-native app (FCM covers realtime), never
/// when push permission is already `granted` (the service worker covers
/// realtime); SSE is only the fallback for denied/undecided/missing
/// Notification API. The gate is a *client* decision in TS — the stream
/// route itself receives no gate inputs and does not refuse on them —
/// so this is kept for parity and not enforced server-side.
#[allow(dead_code)]
pub fn should_open_sse_stream(permission: Option<&str>, is_capacitor_native: bool) -> bool {
    if is_capacitor_native {
        return false;
    }
    permission != Some("granted")
}

// --- In-process broker (mirrors lib/notifications/realtime-broker.ts) ---

type Brokers = Mutex<HashMap<String, broadcast::Sender<StreamNotification>>>;

static BROKERS: OnceLock<Brokers> = OnceLock::new();

fn brokers() -> &'static Brokers {
    BROKERS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn subscribe(system_id: &str) -> broadcast::Receiver<StreamNotification> {
    let mut map = brokers()
        .lock()
        .expect("notification broker mutex poisoned");
    map.entry(system_id.to_owned())
        .or_insert_with(|| broadcast::channel(BROADCAST_CAPACITY).0)
        .subscribe()
}

/// Publishes one emit-time snapshot to every current subscriber of
/// `system_id` — and no one else. Mirrors TS `publishNotification`,
/// called there from `create-notification.ts` after the row insert.
///
/// `#[allow(dead_code)]`: no Rust caller publishes yet (notification
/// creation still lives in TS/store SQL); this is the wiring point for
/// the slice that moves creation into the server. Until then the stream
/// still delivers everything via the DB poll.
#[allow(dead_code)]
pub fn publish_notification(system_id: &str, notification: StreamNotification) {
    let sender = {
        let mut map = brokers()
            .lock()
            .expect("notification broker mutex poisoned");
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

// --- Handler ---

#[derive(Deserialize)]
struct StreamQuery {
    token: Option<String>,
}

fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = raw.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    (!token.is_empty()).then(|| token.to_owned())
}

fn plain(status: StatusCode, body: &'static str) -> Response {
    (status, body).into_response()
}

fn unauthorized() -> Response {
    plain(StatusCode::UNAUTHORIZED, "Unauthorized")
}

async fn stream_notifications(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Query(query): Query<StreamQuery>,
) -> Response {
    let presented = query
        .token
        .filter(|token| !token.is_empty())
        .or_else(|| bearer_token(&headers));

    let system_id = match presented {
        Some(token) => match validate_token(&pool, &token).await {
            Ok(Some(system_id)) => {
                // A valid cookie session for a different system refuses
                // the token (foreign-system use); no/invalid cookie is
                // fine — token-only clients have no session.
                if let Ok(session) = identity(&pool, &headers).await
                    && session.system_id != system_id
                {
                    return unauthorized();
                }
                system_id
            }
            Ok(None) => return unauthorized(),
            Err(_) => {
                return plain(StatusCode::SERVICE_UNAVAILABLE, "Service Unavailable");
            }
        },
        None => match identity(&pool, &headers).await {
            Ok(session) => session.system_id,
            Err(StatusCode::UNAUTHORIZED) => return unauthorized(),
            Err(_) => {
                return plain(StatusCode::SERVICE_UNAVAILABLE, "Service Unavailable");
            }
        },
    };

    // Cursor starts "now", like TS `lastSentAt`: nothing before connect
    // is replayed (the client revalidates its inbox on `ready`).
    let cursor = match utc_now_iso(&pool).await {
        Ok(cursor) => cursor,
        Err(_) => {
            return plain(StatusCode::SERVICE_UNAVAILABLE, "Service Unavailable");
        }
    };

    let (tx, rx) = mpsc::channel(EVENT_CHANNEL_CAPACITY);
    tokio::spawn(produce(pool, system_id, cursor, tx));

    let sse = Sse::new(EventStream { rx }).keep_alive(
        KeepAlive::new()
            .interval(HEARTBEAT_INTERVAL)
            .text("heartbeat"),
    );
    let mut response = sse.into_response();
    let resp_headers = response.headers_mut();
    resp_headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-cache, no-transform"),
    );
    resp_headers.insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
    resp_headers.insert(
        HeaderName::from_static("x-accel-buffering"),
        HeaderValue::from_static("no"),
    );
    response
}

/// Per-connection producer: retry + ready preamble, then broker events
/// raced against the DB poll and the auto-close deadline. Any send
/// failure means the client went away — the task ends, which drops the
/// broker receiver and releases everything, like TS `cleanup()` on
/// cancel.
async fn produce(pool: PgPool, system_id: String, mut cursor: String, tx: mpsc::Sender<Event>) {
    if tx
        .send(Event::default().retry(Duration::from_millis(1000)))
        .await
        .is_err()
    {
        return;
    }
    if tx
        .send(Event::default().event("ready").data("{}"))
        .await
        .is_err()
    {
        return;
    }

    let mut seen = SeenIds::new();
    let mut broker_rx = subscribe(&system_id);

    let mut poll_timer = tokio::time::interval(POLL_INTERVAL);
    poll_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // TS `setInterval` first fires after one interval, not immediately.
    poll_timer.tick().await;

    let deadline = tokio::time::sleep(AUTO_CLOSE);
    tokio::pin!(deadline);

    loop {
        tokio::select! {
            _ = poll_timer.tick() => {
                match list_since(&pool, &system_id, &cursor, POLL_LIMIT).await {
                    Ok(rows) => {
                        for row in &rows {
                            if row.created_at > cursor {
                                cursor.clone_from(&row.created_at);
                            }
                            if !send_notification(&tx, &mut seen, row).await {
                                return;
                            }
                        }
                    }
                    Err(error) => {
                        eprintln!("[notifications] SSE poll failed: {error}");
                    }
                }
            }
            message = broker_rx.recv() => {
                match message {
                    Ok(notification) => {
                        if !send_notification(&tx, &mut seen, &notification).await {
                            return;
                        }
                    }
                    // Overflowed for this subscriber: the next DB poll
                    // redelivers by id cursor, so just keep going.
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return,
                }
            }
            _ = &mut deadline => return,
        }
    }
}

/// Sends one `notification` event unless this connection already sent
/// that id (broker and poll can both surface the same row). Returns
/// `false` when the client channel is closed.
async fn send_notification(
    tx: &mpsc::Sender<Event>,
    seen: &mut SeenIds,
    notification: &StreamNotification,
) -> bool {
    if !seen.mark_new(&notification.id) {
        return true;
    }
    let event = match Event::default()
        .event("notification")
        .json_data(notification)
    {
        Ok(event) => event,
        // The snapshot is a plain struct; a serialization failure drops
        // this event only, like the TS client's malformed-event guard.
        Err(_) => return true,
    };
    tx.send(event).await.is_ok()
}

struct EventStream {
    rx: mpsc::Receiver<Event>,
}

impl futures_core::Stream for EventStream {
    type Item = Result<Event, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        match self.rx.poll_recv(cx) {
            Poll::Ready(Some(event)) => Poll::Ready(Some(Ok(event))),
            Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse_gate_matches_ts() {
        // Capacitor-native: never, whatever the permission.
        for permission in [Some("granted"), Some("denied"), Some("default"), None] {
            assert!(!should_open_sse_stream(permission, true));
        }
        // Push granted in a browser tab: service worker covers realtime.
        assert!(!should_open_sse_stream(Some("granted"), false));
        // Denied / undecided / API missing: fall back to SSE.
        assert!(should_open_sse_stream(Some("denied"), false));
        assert!(should_open_sse_stream(Some("default"), false));
        assert!(should_open_sse_stream(None, false));
    }

    #[test]
    fn bearer_token_parsing() {
        let mut headers = HeaderMap::new();
        assert_eq!(bearer_token(&headers), None);
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer abc123"),
        );
        assert_eq!(bearer_token(&headers).as_deref(), Some("abc123"));
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("bearer  spaced  "),
        );
        assert_eq!(bearer_token(&headers).as_deref(), Some("spaced"));
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Basic abc123"),
        );
        assert_eq!(bearer_token(&headers), None);
    }
}
