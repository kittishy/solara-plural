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
    BuiltHttpRequest, FCM_FAILED, FCM_NOT_CONFIGURED, FcmConfig, FcmServiceAccount,
    PushCryptoSecrets, PushDeliveryError, PushTokenError, StoredPushToken, VapidConfig,
    WEB_PUSH_ENDPOINT_BLOCKED, WEB_PUSH_FAILED, WEB_PUSH_NOT_CONFIGURED, WEB_PUSH_RETRY_DELAY_MS,
    WebPushSubscriptionKeys, build_fcm_message_request, build_fcm_oauth_jwt,
    build_fcm_oauth_token_request, build_web_push_request, classify_fcm_response,
    classify_web_push_status, find_active_token, insert_delivery, insert_test_notification,
    is_transient_web_push_error, now_unix_seconds, parse_fcm_access_token,
    parse_web_subscription_json, register_native_token, register_web_token, revoke_native_token,
    revoke_token_by_id, revoke_web_token, web_push_payload_json,
};
use sqlx::PgPool;
use std::time::Duration;

/// Real delivery, mirroring the TS test route's two provider round-trips
/// (`app/api/notifications/test/route.ts`):
///
/// * Web Push (`lib/notifications/web-push.ts`, `web-push` npm): the store
///   builds a VAPID ES256-signed, `http-ece` `aes128gcm`-encrypted POST
///   (`TTL: 86400`, `Urgency: high`); this module executes it over HTTPS
///   and applies the TS one-retry rule for transient codes.
/// * FCM (`lib/notifications/fcm.ts`, `firebase-admin`): the store builds
///   the RS256 service-account OAuth2 assertion and the HTTP v1
///   `messages:send` request; this module exchanges the token once and
///   posts each message with it.
///
/// Error codes, counts and revocation predicates are exactly the TS ones:
/// `web_push_not_configured` / `web_push_<status>` / `web_push_failed`,
/// `fcm_not_configured` / `fcm_config_error:…` / `messaging/…` /
/// `fcm_failed`, revoke on `web_push_404|410` and on
/// `messaging/registration-token-not-registered|invalid-registration-token`.
/// MJ-2 deviations (deliberate, see `docs/rust/SECURITY_REVIEW.md`): a
/// stored endpoint that is not an allowlisted push-service host over HTTPS
/// fails per-device with `web_push_endpoint_blocked` and is never POSTed
/// to, and the HTTP client never follows redirects (see `http_client`).
const TEST_PUSH_TITLE: &str = "Solara";
const TEST_PUSH_BODY: &str = "Tudo certo! Suas notificações estão ativas. 🌟";
const TEST_PUSH_URL: &str = "/notifications";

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

    // MJ-2 deliberate choice: registration accepts the endpoint exactly
    // like TS `readSubscription` (any non-empty trimmed string) and stores
    // it unvalidated, preserving registration parity. SSRF validation
    // happens at delivery time instead: the store's
    // `build_web_push_request` allowlist blocks non-push hosts before any
    // network call, surfacing `web_push_endpoint_blocked` per device.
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
    error_code: Option<String>,
}

impl SendResult {
    fn success() -> Self {
        Self {
            success: true,
            error_code: None,
        }
    }

    fn failure(error_code: impl Into<String>) -> Self {
        Self {
            success: false,
            error_code: Some(error_code.into()),
        }
    }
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
    // Full subscription for the real Web Push send; `None` when the stored
    // payload is not a well-formed subscription (TS then fails that device
    // with `web_push_failed` inside `sendNotification`).
    subscription: Option<WebPushSubscriptionKeys>,
}

struct FcmSendable {
    token_row: StoredPushToken,
    // The exact trimmed token the TS route passes to `sendFcmMessages`.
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
            let subscription = parse_web_subscription_json(&decrypted);
            web_sendable.push(WebSendable {
                token_row,
                endpoint,
                subscription,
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

    // Real provider round-trips, exactly like the TS route awaits
    // `sendPushMessages` then `sendFcmMessages`. The notification id is
    // part of both payloads; when the logging insert above failed, TS
    // still sends with its pre-generated id — the Rust insert generates
    // the id internally, so the unlogged fallback is a fixed marker.
    let payload_notification_id = notification
        .clone()
        .unwrap_or_else(|| "selftest-unlogged".to_owned());
    let client = http_client();
    let vapid_config = VapidConfig::from_env();
    let mut web_results: Vec<SendResult> = Vec::with_capacity(web_sendable.len());
    for item in &web_sendable {
        web_results.push(
            send_web_push(
                &client,
                vapid_config.as_ref(),
                item,
                &payload_notification_id,
            )
            .await,
        );
    }
    let fcm_results: Vec<SendResult> =
        send_fcm_messages(&client, &fcm_sendable, &payload_notification_id).await;

    let mut devices: Vec<Value> = Vec::new();
    for (item, result) in web_sendable.iter().zip(&web_results) {
        record_delivery(
            &pool,
            notification.as_deref(),
            item,
            result,
            should_revoke_web(result.error_code.as_deref()),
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
            should_revoke_fcm(result.error_code.as_deref()),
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
            result.error_code.as_deref(),
        )
        .await;
    }
    if !result.success && revoke {
        let _ = revoke_token_by_id(pool, item.push_token_id()).await;
    }
}

/// One bounded HTTPS client for the provider round-trips. The 10s timeout
/// only bounds a hung endpoint; TS sets no explicit timeout.
///
/// Redirects are never followed (`Policy::none()`, MJ-2): the TS web-push
/// library sends via Node's raw `https.request`, which does not follow
/// redirects either — a 3xx response rejects there with its status code
/// (→ `web_push_<status>` here via `classify_web_push_status`), exactly
/// the outcome with redirects disabled. Following them would let a
/// push-service response bounce the signed POST to an arbitrary internal
/// URL. This client is shared with the FCM calls below, whose fixed
/// Google hosts also stop following redirects as a side effect; those
/// endpoints do not redirect in practice, and a 3xx there now fails
/// closed instead of silently following.
fn http_client() -> reqwest::Client {
    // The redirect policy is re-applied in the fallback builder too, so a
    // builder failure can never silently restore follow-redirects.
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .or_else(|_| {
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()
        })
        .unwrap_or_else(|_| reqwest::Client::new())
}

/// Execute a store-built provider request and return `(status, body)`.
/// Transport failures surface as `reqwest::Error` (no HTTP status), which
/// the callers map to the TS no-statusCode codes.
async fn execute_built_request(
    client: &reqwest::Client,
    request: &BuiltHttpRequest,
) -> Result<(u16, String), reqwest::Error> {
    let mut builder = client.post(&request.url);
    for (name, value) in &request.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    let response = builder.body(request.body.clone()).send().await?;
    let status = response.status().as_u16();
    let text = response.text().await.unwrap_or_default();
    Ok((status, text))
}

/// TS `sendOnePushMessage` + the spaced retry in `sendPushMessages`:
/// rebuild/re-encrypt per attempt, retry once after
/// `WEB_PUSH_RETRY_DELAY_MS` only for the transient code set.
async fn send_web_push(
    client: &reqwest::Client,
    config: Option<&VapidConfig>,
    item: &WebSendable,
    notification_id: &str,
) -> SendResult {
    let Some(config) = config else {
        return SendResult::failure(WEB_PUSH_NOT_CONFIGURED);
    };
    let Some(subscription) = &item.subscription else {
        // TS: `generateRequestDetails` throws inside `sendNotification`
        // and `sendOnePushMessage` reports it without a status code.
        return SendResult::failure(WEB_PUSH_FAILED);
    };
    let payload = web_push_payload_json(
        TEST_PUSH_TITLE,
        TEST_PUSH_BODY,
        notification_id,
        TEST_PUSH_URL,
    );

    let mut attempt = 0;
    loop {
        attempt += 1;
        let outcome = match build_web_push_request(
            config,
            subscription,
            payload.as_bytes(),
            now_unix_seconds(),
        ) {
            Ok(request) => match execute_built_request(client, &request).await {
                Ok((status, _)) => match classify_web_push_status(status) {
                    None => SendResult::success(),
                    Some(code) => SendResult::failure(code),
                },
                // No HTTP status (network/timeout): TS https error path.
                Err(_) => SendResult::failure(WEB_PUSH_FAILED),
            },
            // MJ-2: endpoint outside the push-service allowlist — no
            // request was built or sent. Distinct per-device code, not in
            // the transient retry set, and never revokes the token.
            Err(PushDeliveryError::EndpointBlocked) => {
                SendResult::failure(WEB_PUSH_ENDPOINT_BLOCKED)
            }
            // VAPID/subscription validation or encryption failure: TS
            // `sendOnePushMessage` catch without `statusCode`.
            Err(_) => SendResult::failure(WEB_PUSH_FAILED),
        };
        let transient = outcome
            .error_code
            .as_deref()
            .is_some_and(is_transient_web_push_error);
        if outcome.success || !transient || attempt >= 2 {
            return outcome;
        }
        tokio::time::sleep(Duration::from_millis(WEB_PUSH_RETRY_DELAY_MS)).await;
    }
}

/// google-auth-library token exchange: RS256 assertion POST, then the
/// `access_token` is reused for every message in this batch (TS caches it
/// on the firebase app the same way). Any failure collapses to
/// `fcm_failed`, the TS fallback for errors without a firebase code.
async fn exchange_fcm_access_token(
    client: &reqwest::Client,
    account: &FcmServiceAccount,
) -> Result<String, String> {
    let assertion =
        build_fcm_oauth_jwt(account, now_unix_seconds()).map_err(|_| FCM_FAILED.to_owned())?;
    let request = build_fcm_oauth_token_request(&assertion);
    let (status, text) = execute_built_request(client, &request)
        .await
        .map_err(|_| FCM_FAILED.to_owned())?;
    parse_fcm_access_token(status, &text)
}

/// TS `sendFcmMessages`: config resolution first (per-message
/// `fcm_not_configured` / `fcm_config_error:…`), one OAuth2 exchange, then
/// one `messages:send` POST per device. Sends are sequential here where TS
/// uses `Promise.all`; the device lookup yields at most one row (primary
/// key), so ordering/parallelism cannot change the outcome.
async fn send_fcm_messages(
    client: &reqwest::Client,
    items: &[FcmSendable],
    notification_id: &str,
) -> Vec<SendResult> {
    if items.is_empty() {
        return Vec::new();
    }
    let account = match FcmServiceAccount::from_env() {
        FcmConfig::Ready(account) => account,
        FcmConfig::Missing => {
            return items
                .iter()
                .map(|_| SendResult::failure(FCM_NOT_CONFIGURED))
                .collect();
        }
        FcmConfig::ConfigError(code) => {
            return items
                .iter()
                .map(|_| SendResult::failure(code.clone()))
                .collect();
        }
    };
    let access_token = match exchange_fcm_access_token(client, &account).await {
        Ok(token) => token,
        Err(code) => {
            return items
                .iter()
                .map(|_| SendResult::failure(code.clone()))
                .collect();
        }
    };

    let mut results = Vec::with_capacity(items.len());
    for item in items {
        let mut request = build_fcm_message_request(
            &account,
            &item.token,
            TEST_PUSH_TITLE,
            TEST_PUSH_BODY,
            notification_id,
            TEST_PUSH_URL,
        );
        request.push_header("Authorization", format!("Bearer {access_token}"));
        let result = match execute_built_request(client, &request).await {
            Ok((status, text)) => match classify_fcm_response(status, &text) {
                None => SendResult::success(),
                Some(code) => SendResult::failure(code),
            },
            Err(_) => SendResult::failure(FCM_FAILED),
        };
        results.push(result);
    }
    results
}
