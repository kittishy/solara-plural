use crate::api::{ApiError, success};
use crate::auth_http::identity;
use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::{Map, Value, json};
use solara_store::push_tokens::{
    PushCryptoSecrets, PushTokenError, StoredPushToken, find_active_token, insert_delivery,
    insert_test_notification, register_native_token, register_web_token, revoke_native_token,
    revoke_token_by_id, revoke_web_token,
};
use sqlx::PgPool;

/// DELIVERY STUB — read before wiring real delivery.
///
/// The TS test route (`app/api/notifications/test/route.ts`) awaits two real
/// provider round-trips:
///
/// * Web Push (`lib/notifications/web-push.ts`, `web-push` npm): VAPID
///   ES256-JWT signing, `http-ece` `aes128gcm` payload encryption
///   (ECDH P-256 against the subscription `p256dh` key + HKDF with the
///   subscription `auth` secret), then HTTPS POST to the subscription
///   endpoint with `TTL`/`Urgency` headers.
/// * FCM (`lib/notifications/fcm.ts`, `firebase-admin`): RS256 service-account
///   OAuth2 token exchange, then POST to
///   `fcm.googleapis.com/v1/projects/<project>/messages:send`.
///
/// Neither is implementable with the workspace's current dependency set: there
/// is no P-256 ECDH/ECDSA crate, no `http-ece`/web-push implementation, no
/// RSA/JWT signing crate, and no HTTP client at all. Adding those is a
/// dependency/lockfile decision for the orchestrator; inventing a weaker
/// ad-hoc protocol here would silently break real endpoints. Until that
/// slice lands, the send below is an honest stub: DB-side selection,
/// decryption classification, notification/delivery logging and revocation
/// all run exactly like TS, and each device reports `success: false` with a
/// `*_not_implemented` error code (distinct from the TS "not configured"
/// codes so a missing delivery implementation is never mistaken for missing
/// env configuration).
const WEB_PUSH_NOT_IMPLEMENTED: &str = "web_push_not_implemented";
const FCM_NOT_IMPLEMENTED: &str = "fcm_not_implemented";

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/notifications/tokens",
            post(register_web).delete(revoke_web),
        )
        .route(
            "/api/notifications/native-tokens",
            post(register_native).delete(revoke_native),
        )
        .route("/api/notifications/test", post(test_send))
}

fn parse_record(body: &Bytes) -> Result<Map<String, Value>, ApiError> {
    let value: Value = serde_json::from_slice(body)
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "Invalid JSON payload".into()))?;
    value.as_object().cloned().ok_or_else(|| {
        ApiError(
            StatusCode::BAD_REQUEST,
            "JSON payload must be an object".into(),
        )
    })
}

fn js_trimmed(value: Option<&Value>) -> Option<String> {
    let text = value.and_then(Value::as_str)?;
    let trimmed = solara_domain::trim_js(text);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Mirror JS `String.slice(0, 500)` (UTF-16 code units), as
/// `request.headers.get('user-agent')?.slice(0, 500) ?? null` in TS.
fn js_slice(value: &str, max_utf16_units: usize) -> String {
    let units: Vec<u16> = value.encode_utf16().take(max_utf16_units).collect();
    String::from_utf16_lossy(&units)
}

fn user_agent(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(|value| js_slice(value, 500))
}

fn bad_request(message: &str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, message.to_owned())
}

/// Device-id / FCM-token length checks in TS use JS `.length` (UTF-16 units).
fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn token_error(error: PushTokenError) -> ApiError {
    match error {
        // Never leak which secret is missing or how it is configured.
        PushTokenError::Crypto(_) => ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Service Unavailable".into(),
        ),
        PushTokenError::Database(error) => ApiError::from(error),
    }
}

/// TS `readSubscription`: non-array object whose `endpoint` and
/// `keys.p256dh` / `keys.auth` are non-empty trimmed strings.
fn read_subscription(value: Option<&Value>) -> Option<(String, String, String)> {
    let subscription = value?.as_object()?;
    let endpoint = js_trimmed(subscription.get("endpoint"))?;
    let keys = subscription.get("keys")?.as_object()?;
    let p256dh = js_trimmed(keys.get("p256dh"))?;
    let auth = js_trimmed(keys.get("auth"))?;
    Some((endpoint, p256dh, auth))
}

/// TS `readFcmToken`: trimmed string of 20..=4096 UTF-16 units.
fn read_fcm_token(value: Option<&Value>) -> Option<String> {
    let token = js_trimmed(value)?;
    (20..=4096).contains(&utf16_len(&token)).then_some(token)
}

/// `new URL(endpoint).host` (lowercased, port included), `unknown` on failure,
/// as the TS devices list reports it.
fn endpoint_host(endpoint: &str) -> String {
    let Some((_, authority)) = endpoint.split_once("://") else {
        return "unknown".to_owned();
    };
    let authority = authority.split(['/', '?', '#']).next().unwrap_or_default();
    let after_userinfo = authority.rsplit('@').next().unwrap_or_default();
    if after_userinfo.is_empty() {
        return "unknown".to_owned();
    }
    after_userinfo.to_lowercase()
}

/// JSON `{success, …}` response builder for the test route's non-envelope
/// shapes (`success: false` with a `data` payload, 409/500 coded errors).
fn json_response(status: StatusCode, body: Value) -> Response {
    (status, Json(body)).into_response()
}

/// Durable fixed-window counter mirroring the TS test limit
/// (`notif-test:{systemId}`, 5 per 10 minutes). Err is the TS 429 body text.
async fn consume_test_limit(pool: &PgPool, system_id: &str) -> Result<(), ApiError> {
    let key = format!("notif-test:{system_id}");
    let (count, retry_after): (i32, i64) = sqlx::query_as(
        "INSERT INTO rate_limits (key, count, reset_at)
         VALUES ($1, 1, now() + interval '10 minutes')
         ON CONFLICT (key) DO UPDATE SET
           count = CASE WHEN rate_limits.reset_at <= now() THEN 1 ELSE rate_limits.count + 1 END,
           reset_at = CASE WHEN rate_limits.reset_at <= now() THEN now() + interval '10 minutes'
                           ELSE rate_limits.reset_at END
         RETURNING count,
                   GREATEST(1, CEIL(EXTRACT(EPOCH FROM (reset_at - now())))::bigint)",
    )
    .bind(&key)
    .fetch_one(pool)
    .await?;
    if count > 5 {
        return Err(ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            format!(
                "Too many test notifications. Try again in {}s.",
                retry_after.max(1)
            ),
        ));
    }
    Ok(())
}

// POST /api/notifications/tokens — body { subscription, context? }
async fn register_web(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let payload = parse_record(&body)?;
    let Some((endpoint, p256dh, auth)) = read_subscription(payload.get("subscription")) else {
        return Err(bad_request("Missing push subscription."));
    };

    // TS: only 'twa' | 'standalone' | 'web' survive; anything else is 'web'.
    let context = payload
        .get("context")
        .and_then(Value::as_str)
        .unwrap_or("web");
    let platform = if ["twa", "standalone", "web"].contains(&context) {
        context
    } else {
        "web"
    };

    let secrets = PushCryptoSecrets::from_env();
    let saved = register_web_token(
        &pool,
        &secrets,
        &owner,
        &endpoint,
        &p256dh,
        &auth,
        platform,
        user_agent(&headers).as_deref(),
    )
    .await
    .map_err(token_error)?;

    let status = if saved.created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok(success(
        status,
        json!({"id": saved.id, "lastSeenAt": saved.last_seen_at}),
    ))
}

// DELETE /api/notifications/tokens — body { endpoint }
async fn revoke_web(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;

    // TS: `parseJsonBody` failure and a missing/invalid endpoint both
    // collapse into the same 'Missing push endpoint.' 400.
    let endpoint = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|value| {
            value
                .as_object()
                .and_then(|object| js_trimmed(object.get("endpoint")))
        });
    let Some(endpoint) = endpoint else {
        return Err(bad_request("Missing push endpoint."));
    };

    revoke_web_token(&pool, &owner, &endpoint).await?;
    Ok(success(StatusCode::OK, json!({"revoked": true})))
}

// POST /api/notifications/native-tokens — body { token }
async fn register_native(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let payload = parse_record(&body)?;
    let Some(token) = read_fcm_token(payload.get("token")) else {
        return Err(bad_request("Missing native FCM token."));
    };

    let secrets = PushCryptoSecrets::from_env();
    let saved = register_native_token(
        &pool,
        &secrets,
        &owner,
        &token,
        user_agent(&headers).as_deref(),
    )
    .await
    .map_err(token_error)?;

    let status = if saved.created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok(success(
        status,
        json!({
            "id": saved.id,
            "platform": saved.platform,
            "lastSeenAt": saved.last_seen_at,
        }),
    ))
}

// DELETE /api/notifications/native-tokens — body { token }
async fn revoke_native(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let payload = parse_record(&body)?;
    let Some(token) = read_fcm_token(payload.get("token")) else {
        return Err(bad_request("Missing native FCM token."));
    };

    revoke_native_token(&pool, &owner, &token).await?;
    Ok(success(StatusCode::OK, json!({"revoked": true})))
}

struct SendResult {
    success: bool,
    error_code: Option<&'static str>,
}

/// TS `shouldRevokePushSubscription`.
fn should_revoke_web(error_code: Option<&str>) -> bool {
    matches!(error_code, Some("web_push_404" | "web_push_410"))
}

/// TS `shouldRevokeFcmToken`.
fn should_revoke_fcm(error_code: Option<&str>) -> bool {
    matches!(
        error_code,
        Some(
            "messaging/registration-token-not-registered" | "messaging/invalid-registration-token"
        )
    )
}

struct WebSendable {
    token_row: StoredPushToken,
    endpoint: Option<String>,
}

struct FcmSendable {
    token_row: StoredPushToken,
    // Held for the real FCM send (see the stub note above); the TS route
    // passes this exact trimmed token to `sendFcmMessages`.
    #[allow(dead_code)]
    token: String,
}

/// TS `readStoredFcmToken` over the decrypted payload.
fn read_stored_fcm_token(json: &str) -> Option<String> {
    let parsed: Value = serde_json::from_str(json).ok()?;
    if parsed.get("provider").and_then(Value::as_str) != Some("fcm") {
        return None;
    }
    js_trimmed(parsed.get("token"))
}

// POST /api/notifications/test — body { deviceId }
async fn test_send(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let payload = parse_record(&body)?;

    // TS validates with a trimmed emptiness check + JS length cap, but
    // queries with the raw (untrimmed) deviceId.
    let device_id = payload.get("deviceId").and_then(Value::as_str);
    let device_id = match device_id {
        Some(value) if !solara_domain::trim_js(value).is_empty() && utf16_len(value) <= 128 => {
            value
        }
        _ => return Err(bad_request("Missing notification device.")),
    };

    consume_test_limit(&pool, &owner).await?;

    let tokens = find_active_token(&pool, &owner, device_id).await?;
    if tokens.is_empty() {
        return Ok(json_response(
            StatusCode::CONFLICT,
            json!({
                "success": false,
                "error": "no_active_subscriptions",
                "data": {"tokens": 0},
            }),
        ));
    }

    let token_count = tokens.len();
    let secrets = PushCryptoSecrets::from_env();
    let mut web_sendable: Vec<WebSendable> = Vec::new();
    let mut fcm_sendable: Vec<FcmSendable> = Vec::new();
    for token_row in tokens {
        if token_row.platform == "android-fcm" {
            if let Ok(decrypted) = secrets.decrypt_push_subscription(&token_row.encrypted_token)
                && let Some(token) = read_stored_fcm_token(&decrypted)
            {
                fcm_sendable.push(FcmSendable { token_row, token });
            }
        } else if let Ok(decrypted) = secrets.decrypt_push_subscription(&token_row.encrypted_token)
            && let Ok(parsed) = serde_json::from_str::<Value>(&decrypted)
        {
            let endpoint = parsed
                .get("endpoint")
                .and_then(Value::as_str)
                .map(str::to_owned);
            web_sendable.push(WebSendable {
                token_row,
                endpoint,
            });
        }
    }

    if web_sendable.is_empty() && fcm_sendable.is_empty() {
        return Ok(json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "success": false,
                "error": "decrypt_failed",
                "data": {"tokens": token_count, "decryptable": 0},
            }),
        ));
    }

    // The notification row MUST exist before delivery rows (FK
    // notification_deliveries.notification_id -> notifications.id). TS logs
    // best-effort: a failed insert only disables delivery logging.
    let notification = insert_test_notification(&pool, &owner).await.ok();

    // STUB SEND (see the note at the top of this file): no provider call is
    // made; every device fails with a `*_not_implemented` code, so the
    // revocation checks below never fire and nothing is reported as sent.
    let web_results: Vec<SendResult> = web_sendable
        .iter()
        .map(|_| SendResult {
            success: false,
            error_code: Some(WEB_PUSH_NOT_IMPLEMENTED),
        })
        .collect();
    let fcm_results: Vec<SendResult> = fcm_sendable
        .iter()
        .map(|_| SendResult {
            success: false,
            error_code: Some(FCM_NOT_IMPLEMENTED),
        })
        .collect();

    let mut devices: Vec<Value> = Vec::new();
    for (item, result) in web_sendable.iter().zip(&web_results) {
        record_delivery(
            &pool,
            notification.as_deref(),
            item,
            result,
            should_revoke_web(result.error_code),
        )
        .await;
        let endpoint_host = item
            .endpoint
            .as_deref()
            .map(endpoint_host)
            .unwrap_or_else(|| "unknown".to_owned());
        devices.push(json!({
            "endpointHost": endpoint_host,
            "platform": item.token_row.platform,
            "success": result.success,
            "errorCode": result.error_code,
        }));
    }
    for (item, result) in fcm_sendable.iter().zip(&fcm_results) {
        record_delivery(
            &pool,
            notification.as_deref(),
            item,
            result,
            should_revoke_fcm(result.error_code),
        )
        .await;
        devices.push(json!({
            "endpointHost": "fcm.googleapis.com",
            "platform": item.token_row.platform,
            "success": result.success,
            "errorCode": result.error_code,
        }));
    }

    let sent = devices
        .iter()
        .filter(|device| device.get("success") == Some(&Value::Bool(true)))
        .count();
    let failed = devices.len() - sent;

    // TS returns this envelope with HTTP 200 whether or not anything sent.
    Ok(json_response(
        StatusCode::OK,
        json!({
            "success": sent > 0,
            "data": {
                "tokens": token_count,
                "sent": sent,
                "failed": failed,
                "devices": devices,
            },
        }),
    ))
}

trait DeliveryItem {
    fn push_token_id(&self) -> &str;
}

impl DeliveryItem for WebSendable {
    fn push_token_id(&self) -> &str {
        &self.token_row.id
    }
}

impl DeliveryItem for FcmSendable {
    fn push_token_id(&self) -> &str {
        &self.token_row.id
    }
}

/// Delivery logging + revocation for one device, both best-effort exactly
/// like the TS route (logging failures never mask the send result).
async fn record_delivery<T: DeliveryItem>(
    pool: &PgPool,
    notification_id: Option<&str>,
    item: &T,
    result: &SendResult,
    revoke: bool,
) {
    if let Some(notification_id) = notification_id {
        let _ = insert_delivery(
            pool,
            notification_id,
            item.push_token_id(),
            result.success,
            result.error_code,
        )
        .await;
    }
    if !result.success && revoke {
        let _ = revoke_token_by_id(pool, item.push_token_id()).await;
    }
}
