use axum::{
    Json,
    body::Bytes,
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use solara_auth::registration::{Signup, SignupError, allow_attempt};
use sqlx::PgPool;
use std::net::SocketAddr;

fn failure(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({"success":false,"error":message}))).into_response()
}

pub(super) async fn register(
    State(pool): State<PgPool>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    match allow_attempt(&pool, super::client_ip(&headers, peer)).await {
        Ok(true) => (),
        Ok(false) => {
            return failure(
                StatusCode::TOO_MANY_REQUESTS,
                "Too many sign-up attempts. Please try again later.",
            );
        }
        Err(_) => return failure(StatusCode::SERVICE_UNAVAILABLE, "Registration unavailable"),
    }
    let value: Value = match serde_json::from_slice(&body) {
        Ok(value) => value,
        Err(_) => return failure(StatusCode::BAD_REQUEST, "Invalid JSON payload"),
    };
    let Some(object) = value.as_object() else {
        return failure(StatusCode::BAD_REQUEST, "JSON payload must be an object");
    };
    let text = |key: &str| object.get(key).and_then(Value::as_str);
    let signup = Signup::validate(
        text("name").unwrap_or(""),
        text("email").unwrap_or(""),
        text("password").unwrap_or(""),
        text("description"),
        text("accountType"),
    );
    let result = match signup {
        Ok(account) => account.save(&pool).await,
        Err(error) => Err(error),
    };
    match result {
        Ok(()) => (
            StatusCode::CREATED,
            Json(json!({"success":true,"data":{"registered":true}})),
        )
            .into_response(),
        Err(SignupError::Required) => failure(
            StatusCode::BAD_REQUEST,
            "Name, email, and password are required",
        ),
        Err(SignupError::Email) => failure(
            StatusCode::BAD_REQUEST,
            "Please enter a valid email address",
        ),
        Err(SignupError::Password) => failure(
            StatusCode::BAD_REQUEST,
            "Password must be at least 8 characters",
        ),
        Err(SignupError::Duplicate) => failure(
            StatusCode::CONFLICT,
            "An account with that email already exists",
        ),
        Err(SignupError::Unavailable) => {
            failure(StatusCode::SERVICE_UNAVAILABLE, "Registration unavailable")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use sqlx::postgres::PgPoolOptions;

    #[tokio::test]
    #[ignore = "requires disposable local PostgreSQL in SOLARA_AUTH_TEST_DB"]
    async fn signup_contract_and_durable_quota() {
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect(&std::env::var("SOLARA_AUTH_TEST_DB").unwrap())
            .await
            .unwrap();
        sqlx::raw_sql("CREATE TEMP TABLE systems(id text primary key,name text not null,email text unique,password_hash text,description text,account_type text,suspended_at timestamp,created_at timestamp,updated_at timestamp);
        CREATE TEMP TABLE rust_sessions(token_digest bytea PRIMARY KEY,system_id text,expires_at timestamptz); CREATE TEMP TABLE rate_limits(key text primary key,count int not null,reset_at timestamp not null)")
            .execute(&pool).await.unwrap();
        let peer: SocketAddr = "127.0.0.1:12000".parse().unwrap();
        let send = |body: &'static str| {
            register(
                State(pool.clone()),
                ConnectInfo(peer),
                HeaderMap::new(),
                Bytes::from_static(body.as_bytes()),
            )
        };
        let body = r#"{"name":" My system ","email":" A@sample.test ","password":"sample password","description":"  ","accountType":"singlet"}"#;
        assert_eq!(send("[").await.status(), StatusCode::BAD_REQUEST);
        assert_eq!(send("[]").await.status(), StatusCode::BAD_REQUEST);
        let ok = send(body).await;
        assert_eq!(ok.status(), StatusCode::CREATED);
        assert!(!ok.headers().contains_key("set-cookie"));
        let json: Value =
            serde_json::from_slice(&to_bytes(ok.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(json, json!({"success":true,"data":{"registered":true}}));
        assert_eq!(send(body).await.status(), StatusCode::CONFLICT);
        assert_eq!(send("{}").await.status(), StatusCode::BAD_REQUEST);
        assert_eq!(send(body).await.status(), StatusCode::TOO_MANY_REQUESTS);
        let account: (String, String, Option<String>, String, bool) = sqlx::query_as(
            "SELECT name,email,description,account_type,password_hash LIKE '$2%$12$%' FROM systems",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            account,
            (
                "My system".into(),
                "a@sample.test".into(),
                None,
                "singlet".into(),
                true
            )
        );
        let time_left: f64 = sqlx::query_scalar("SELECT extract(epoch from reset_at - (now() AT TIME ZONE current_setting('TimeZone')))::float8 FROM rate_limits")
            .fetch_one(&pool).await.unwrap();
        assert!((3500.0..=3600.0).contains(&time_left));
        assert!(matches!(
            solara_auth::login(&pool, peer.ip(), "A@SAMPLE.TEST", "sample password").await,
            Ok(Some(_))
        ));
    }
}
