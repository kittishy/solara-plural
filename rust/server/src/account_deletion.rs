use crate::{
    api::{ApiError, success},
    auth_http::identity,
};
use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::delete,
};
use serde_json::{Value, json};
use sqlx::PgPool;

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/account/deletion", delete(schedule).post(cancel))
}

const ISO_UTC: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";

fn js_trim(value: &str) -> &str {
    value.trim_matches(|c: char| {
        matches!(
            c,
            '\u{0009}'
                | '\u{000A}'
                | '\u{000B}'
                | '\u{000C}'
                | '\u{0020}'
                | '\u{00A0}'
                | '\u{1680}'
                | '\u{2000}'
                ..='\u{200A}'
                    | '\u{2028}'
                    | '\u{2029}'
                    | '\u{202F}'
                    | '\u{205F}'
                    | '\u{3000}'
                    | '\u{FEFF}'
        )
    })
}

fn normalize_email(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .map(|s| js_trim(s).to_lowercase())
        .unwrap_or_default()
}

fn parse_record(body: &Bytes) -> Result<serde_json::Map<String, Value>, ApiError> {
    let value: Value = serde_json::from_slice(body)
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "Invalid JSON payload".into()))?;
    value.as_object().cloned().ok_or_else(|| {
        ApiError(
            StatusCode::BAD_REQUEST,
            "JSON payload must be an object".into(),
        )
    })
}

// DELETE schedules deletion with a 72-hour recovery window; it never deletes now.
async fn schedule(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;
    let object = parse_record(&body)?;

    let row: Option<(String, Option<String>, Option<String>)> = sqlx::query_as(&format!(
        "SELECT email,
                to_char(deletion_requested_at AT TIME ZONE 'UTC', {ISO_UTC}),
                to_char(deletion_scheduled_for AT TIME ZONE 'UTC', {ISO_UTC})
         FROM systems WHERE id = $1"
    ))
    .bind(&owner)
    .fetch_optional(&pool)
    .await?;
    let Some((email, requested_at, scheduled_for)) = row else {
        return Err(ApiError(StatusCode::NOT_FOUND, "Account not found.".into()));
    };

    if let (Some(requested_at), Some(scheduled_for)) = (&requested_at, &scheduled_for) {
        return Ok(success(
            StatusCode::OK,
            json!({
                "deletionRequestedAt": requested_at,
                "deletionScheduledFor": scheduled_for,
                "alreadyScheduled": true,
            }),
        ));
    }

    if normalize_email(object.get("confirmEmail")) != email.to_lowercase() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Type your account email to confirm deletion scheduling.".into(),
        ));
    }
    if object.get("acknowledgeRecoveryWindow") != Some(&Value::Bool(true)) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Please acknowledge the 72-hour recovery window before scheduling deletion.".into(),
        ));
    }

    let updated: Option<(Option<String>, Option<String>)> = sqlx::query_as(&format!(
        "UPDATE systems
         SET deletion_requested_at = now() AT TIME ZONE 'UTC',
             deletion_scheduled_for = now() AT TIME ZONE 'UTC' + interval '72 hours',
             updated_at = now() AT TIME ZONE 'UTC'
         WHERE id = $1
         RETURNING to_char(deletion_requested_at AT TIME ZONE 'UTC', {ISO_UTC}),
                   to_char(deletion_scheduled_for AT TIME ZONE 'UTC', {ISO_UTC})"
    ))
    .bind(&owner)
    .fetch_optional(&pool)
    .await?;
    let Some((requested_at, scheduled_for)) = updated else {
        return Err(ApiError(StatusCode::NOT_FOUND, "Account not found.".into()));
    };

    Ok(success(
        StatusCode::OK,
        json!({
            "deletionRequestedAt": requested_at,
            "deletionScheduledFor": scheduled_for,
        }),
    ))
}

// POST cancels a scheduled deletion inside the recovery window.
async fn cancel(State(pool): State<PgPool>, headers: HeaderMap) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;

    let updated: Option<(String, Option<String>, Option<String>)> = sqlx::query_as(&format!(
        "UPDATE systems
         SET deletion_requested_at = NULL,
             deletion_scheduled_for = NULL,
             updated_at = now() AT TIME ZONE 'UTC'
         WHERE id = $1
         RETURNING id,
                   to_char(deletion_requested_at AT TIME ZONE 'UTC', {ISO_UTC}),
                   to_char(deletion_scheduled_for AT TIME ZONE 'UTC', {ISO_UTC})"
    ))
    .bind(&owner)
    .fetch_optional(&pool)
    .await?;
    let Some((id, requested_at, scheduled_for)) = updated else {
        return Err(ApiError(StatusCode::NOT_FOUND, "Account not found.".into()));
    };

    Ok(success(
        StatusCode::OK,
        json!({
            "id": id,
            "deletionRequestedAt": requested_at,
            "deletionScheduledFor": scheduled_for,
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use axum::response::IntoResponse;
    use sqlx::postgres::PgPoolOptions;

    #[test]
    fn confirm_email_normalization_matches_ts() {
        assert_eq!(
            normalize_email(Some(&json!("  USER@Example.COM "))),
            "user@example.com"
        );
        assert_eq!(normalize_email(Some(&json!(42))), "");
        assert_eq!(normalize_email(None), "");
    }

    #[tokio::test]
    #[ignore = "requires disposable PostgreSQL in SOLARA_AUTH_TEST_DB"]
    async fn schedule_and_cancel_only_the_session_account() {
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect(&std::env::var("SOLARA_AUTH_TEST_DB").unwrap())
            .await
            .unwrap();
        sqlx::raw_sql(
            "CREATE TEMP TABLE systems (id text primary key, email text, deletion_requested_at timestamp, deletion_scheduled_for timestamp, updated_at timestamp, suspended_at timestamptz, account_type text);
             CREATE TEMP TABLE rust_sessions (token_digest bytea, system_id text, expires_at timestamptz);
             INSERT INTO systems (id, email, account_type) VALUES ('a', 'Alice@Example.test', 'system'), ('b', 'b@example.test', 'system');",
        )
        .execute(&pool)
        .await
        .unwrap();

        let headers_for = |token: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(
                "cookie",
                format!("{}={token}", solara_auth::COOKIE_NAME)
                    .parse()
                    .unwrap(),
            );
            headers
        };
        for (token, system_id) in [("00".repeat(32), "a"), ("11".repeat(32), "b")] {
            sqlx::query("INSERT INTO rust_sessions VALUES ($1, $2, now() + interval '1 hour')")
                .bind(solara_auth::session_digest(&token).unwrap().to_vec())
                .bind(system_id)
                .execute(&pool)
                .await
                .unwrap();
        }
        let headers_a = headers_for(&"00".repeat(32));

        async fn body_json(response: Response) -> (StatusCode, Value) {
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
            (status, serde_json::from_slice(&bytes).unwrap())
        }

        // Wrong confirmation email, then unacknowledged window: both refused.
        for (payload, error) in [
            (
                json!({"confirmEmail": "nope@example.test", "acknowledgeRecoveryWindow": true})
                    .to_string(),
                "Type your account email to confirm deletion scheduling.",
            ),
            (
                json!({"confirmEmail": "alice@example.test", "acknowledgeRecoveryWindow": false})
                    .to_string(),
                "Please acknowledge the 72-hour recovery window before scheduling deletion.",
            ),
            (
                json!({"confirmEmail": "alice@example.test", "acknowledgeRecoveryWindow": "true"})
                    .to_string(),
                "Please acknowledge the 72-hour recovery window before scheduling deletion.",
            ),
        ] {
            let (status, body) = body_json(
                schedule(State(pool.clone()), headers_a.clone(), Bytes::from(payload))
                    .await
                    .into_response(),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_eq!(body, json!({"success": false, "error": error}));
        }

        let payload = json!({
            "confirmEmail": "  ALICE@example.test ",
            "acknowledgeRecoveryWindow": true,
        })
        .to_string();
        let (status, body) = body_json(
            schedule(State(pool.clone()), headers_a.clone(), Bytes::from(payload))
                .await
                .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["success"], true);
        let scheduled_for = body["data"]["deletionScheduledFor"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(
            body["data"]["deletionRequestedAt"]
                .as_str()
                .unwrap()
                .ends_with('Z')
        );
        assert!(scheduled_for.ends_with('Z'));
        assert!(body["data"].get("alreadyScheduled").is_none());

        // Scheduling again reports the existing window untouched.
        let payload = json!({"confirmEmail": "wrong@example.test"}).to_string();
        let (status, body) = body_json(
            schedule(State(pool.clone()), headers_a.clone(), Bytes::from(payload))
                .await
                .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["alreadyScheduled"], true);
        assert_eq!(body["data"]["deletionScheduledFor"], scheduled_for);

        // The other account was never touched.
        let other: Option<String> =
            sqlx::query_scalar("SELECT deletion_scheduled_for::text FROM systems WHERE id = 'b'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(other, None);

        // Cancel clears the window and is idempotent.
        for _ in 0..2 {
            let (status, body) = body_json(
                cancel(State(pool.clone()), headers_a.clone())
                    .await
                    .into_response(),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(
                body["data"],
                json!({"id": "a", "deletionRequestedAt": null, "deletionScheduledFor": null})
            );
        }

        // Unauthenticated calls are refused.
        let (status, _) = body_json(
            schedule(
                State(pool.clone()),
                HeaderMap::new(),
                Bytes::from_static(b"{}"),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, _) = body_json(
            cancel(State(pool.clone()), HeaderMap::new())
                .await
                .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
}
