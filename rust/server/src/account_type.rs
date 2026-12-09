use crate::auth_http::identity;
use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::put,
};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgPool;

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/account/type", put(update_account_type))
}

struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"success": false, "error": self.1}))).into_response()
    }
}

impl From<StatusCode> for ApiError {
    fn from(status: StatusCode) -> Self {
        Self(
            status,
            status.canonical_reason().unwrap_or("Request failed").into(),
        )
    }
}

fn success(data: AccountTypeResponse) -> Response {
    (StatusCode::OK, Json(json!({"success": true, "data": data}))).into_response()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AccountType {
    System,
    Singlet,
}

impl AccountType {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "system" => Some(Self::System),
            "singlet" => Some(Self::Singlet),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Singlet => "singlet",
        }
    }
}

/// Mirrors the TS handler: `Boolean(body.acknowledgeDataRisk)`.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(_) => true,
    }
}

/// Error for the row the conditional UPDATE did not touch: either the account
/// is gone (404) or it is an unacknowledged downgrade to singlet (400).
fn blocked_error(account_exists: bool) -> ApiError {
    if account_exists {
        ApiError(
            StatusCode::BAD_REQUEST,
            "Changing a system account to singlet requires acknowledging the data risk.".into(),
        )
    } else {
        ApiError(StatusCode::NOT_FOUND, "Account not found.".into())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AccountTypeResponse {
    id: String,
    name: String,
    email: String,
    account_type: String,
    // Rendered in SQL (UTC, milliseconds) so no chrono decode is needed here.
    updated_at: String,
}

// PUT /api/account/type
// Body: { accountType: "system" | "singlet", acknowledgeDataRisk?: boolean }
async fn update_account_type(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;

    let value: Value = serde_json::from_slice(&body)
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "Invalid JSON payload".into()))?;
    let Some(object) = value.as_object() else {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "JSON payload must be an object".into(),
        ));
    };

    let account_type = object
        .get("accountType")
        .and_then(Value::as_str)
        .and_then(AccountType::parse)
        .ok_or_else(|| {
            ApiError(
                StatusCode::BAD_REQUEST,
                "Invalid account type. Use \"system\" or \"singlet\".".into(),
            )
        })?;
    let acknowledge = truthy(object.get("acknowledgeDataRisk"));

    // Atomic: the acknowledgement condition is part of the UPDATE itself, so
    // a concurrent type change cannot slip an unacknowledged downgrade past
    // the check. Scoped to the session's system id only.
    let row: Option<(String, String, String, String, String)> = sqlx::query_as(
        "UPDATE systems
         SET account_type = $2, updated_at = now() AT TIME ZONE 'UTC'
         WHERE id = $1
           AND ($2 <> 'singlet' OR account_type = 'singlet' OR $3)
         RETURNING id, name, email, account_type,
                   to_char(updated_at, 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS updated_at",
    )
    .bind(&owner)
    .bind(account_type.as_str())
    .bind(acknowledge)
    .fetch_optional(&pool)
    .await
    .map_err(|_| ApiError::from(StatusCode::SERVICE_UNAVAILABLE))?;

    let Some((id, name, email, account_type, updated_at)) = row else {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM systems WHERE id = $1)")
            .bind(&owner)
            .fetch_one(&pool)
            .await
            .map_err(|_| ApiError::from(StatusCode::SERVICE_UNAVAILABLE))?;
        return Err(blocked_error(exists));
    };

    Ok(success(AccountTypeResponse {
        id,
        name,
        email,
        account_type,
        updated_at,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use sqlx::postgres::PgPoolOptions;

    #[test]
    fn parses_only_system_or_singlet() {
        assert_eq!(AccountType::parse("system"), Some(AccountType::System));
        assert_eq!(AccountType::parse("singlet"), Some(AccountType::Singlet));
        assert_eq!(AccountType::parse("SYSTEM"), None);
        assert_eq!(AccountType::parse(""), None);
        assert_eq!(AccountType::parse("admin"), None);
    }

    #[test]
    fn acknowledge_uses_js_truthiness() {
        assert!(truthy(Some(&json!(true))));
        assert!(truthy(Some(&json!("false"))));
        assert!(truthy(Some(&json!(1))));
        assert!(truthy(Some(&json!({}))));
        assert!(!truthy(Some(&json!(false))));
        assert!(!truthy(Some(&json!(0))));
        assert!(!truthy(Some(&json!(""))));
        assert!(!truthy(Some(&Value::Null)));
        assert!(!truthy(None));
    }

    #[test]
    fn blocked_update_distinguishes_missing_from_unacknowledged() {
        let missing = blocked_error(false);
        assert_eq!(missing.0, StatusCode::NOT_FOUND);
        assert_eq!(missing.1, "Account not found.");

        let downgrade = blocked_error(true);
        assert_eq!(downgrade.0, StatusCode::BAD_REQUEST);
        assert_eq!(
            downgrade.1,
            "Changing a system account to singlet requires acknowledging the data risk."
        );
    }

    #[test]
    fn response_serializes_to_ts_contract() {
        let response = AccountTypeResponse {
            id: "sys-1".into(),
            name: "My system".into(),
            email: "a@sample.test".into(),
            account_type: "singlet".into(),
            updated_at: "2026-01-02T03:04:05.123Z".into(),
        };
        assert_eq!(
            serde_json::to_value(&response).unwrap(),
            json!({
                "id": "sys-1",
                "name": "My system",
                "email": "a@sample.test",
                "accountType": "singlet",
                "updatedAt": "2026-01-02T03:04:05.123Z"
            })
        );
    }

    #[tokio::test]
    async fn unauthenticated_requests_get_401_before_body_parsing() {
        // Lazy pool: identity() rejects the missing cookie before any query,
        // so this runs without a database (same order as requireAuth in TS).
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://invalid.invalid/db")
            .unwrap();
        let result = update_account_type(
            State(pool),
            HeaderMap::new(),
            Bytes::from_static(b"not json"),
        )
        .await;
        let response = result.err().unwrap().into_response();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let json: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(json, json!({"success": false, "error": "Unauthorized"}));
    }

    #[tokio::test]
    #[ignore = "requires disposable PostgreSQL in SOLARA_AUTH_TEST_DB"]
    async fn downgrade_requires_confirmation_and_only_updates_the_session_owner() {
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect(&std::env::var("SOLARA_AUTH_TEST_DB").unwrap())
            .await
            .unwrap();
        sqlx::raw_sql("CREATE TEMP TABLE systems (id text primary key, name text, email text, account_type text, updated_at timestamp, suspended_at timestamp);
            CREATE TEMP TABLE rust_sessions (token_digest bytea, system_id text, expires_at timestamptz);
            INSERT INTO systems (id,name,email,account_type) VALUES ('a','A','a@example.test','system'),('b','B','b@example.test','system')")
            .execute(&pool).await.unwrap();
        let token = "00".repeat(32);
        sqlx::query("INSERT INTO rust_sessions VALUES ($1,'a',now() + interval '1 hour')")
            .bind(solara_auth::session_digest(&token).unwrap().to_vec())
            .execute(&pool)
            .await
            .unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            "cookie",
            format!("{}={token}", solara_auth::COOKIE_NAME)
                .parse()
                .unwrap(),
        );
        for (confirm, expected) in [
            (false, StatusCode::BAD_REQUEST),
            (true, StatusCode::OK),
            (false, StatusCode::OK),
        ] {
            let body =
                json!({"accountType":"singlet","systemId":"b","acknowledgeDataRisk":confirm})
                    .to_string();
            let result =
                update_account_type(State(pool.clone()), headers.clone(), Bytes::from(body))
                    .await
                    .into_response();
            assert_eq!(result.status(), expected);
            if expected.is_success() {
                let body: Value =
                    serde_json::from_slice(&to_bytes(result.into_body(), 4096).await.unwrap())
                        .unwrap();
                assert_eq!(body["data"]["id"], "a");
                assert!(body["data"]["updatedAt"].as_str().unwrap().ends_with('Z'));
            }
        }
        assert_eq!(
            sqlx::query_scalar::<_, String>("SELECT account_type FROM systems WHERE id='b'")
                .fetch_one(&pool)
                .await
                .unwrap(),
            "system"
        );
    }
}
