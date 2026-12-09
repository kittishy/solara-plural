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
    routing::get,
};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

/// Body limit the integrator must apply to [`routes`] (e.g. via
/// `DefaultBodyLimit::max(REQUIRED_BODY_LIMIT)` at the merge point; the
/// 16 KiB auth limit is far too small here).
///
/// TS accepts https avatar URLs up to 2,048 characters and base64 data-URL
/// avatars up to 600,000 characters (`lib/api/validate.ts`). Those caps are
/// JS string lengths (UTF-16 code units), so a maximally sized data URL made
/// of multi-byte characters can occupy up to ~1.8 MB on the wire. 2 MiB
/// covers that worst case plus JSON overhead; ordinary ASCII base64 payloads
/// (what the client encoder produces, ~480 KB worst case) need only ~600 KiB.
pub const REQUIRED_BODY_LIMIT: usize = 2 * 1024 * 1024;

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/account/profile", get(get_profile).put(update_profile))
}

// ---------------------------------------------------------------------------
// TS string semantics (app/api/account/profile/route.ts)
//
// JS `trim()`, `.length` and `.slice()` operate on UTF-16 code units, not on
// Unicode scalar values or bytes. Preserving the TS contract therefore means
// measuring and truncating in UTF-16 units, and trimming exactly the JS
// whitespace set (which differs from Rust's `char::is_whitespace`: JS also
// trims U+FEFF, and does not trim U+0085).
// ---------------------------------------------------------------------------

/// Whitespace trimmed by JS `String.prototype.trim`: WhiteSpace + line
/// terminators (TAB, VT, FF, SP, NBSP, ZWNBSP, other Zs separators, LF, CR,
/// LS, PS).
fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{0009}'
            | '\u{000A}'
            | '\u{000B}'
            | '\u{000C}'
            | '\u{000D}'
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
}

fn js_trim(value: &str) -> &str {
    value.trim_matches(is_js_whitespace)
}

/// JS `value.length`.
fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

/// JS `value.slice(0, max)` in UTF-16 code units. A slice ending inside a
/// surrogate pair yields a lone surrogate in JS; when such a string is stored
/// in Postgres (UTF-8 on the wire) it becomes U+FFFD, which is what
/// `String::from_utf16_lossy` produces here.
fn js_slice(value: &str, max_utf16_units: usize) -> String {
    let units: Vec<u16> = value.encode_utf16().take(max_utf16_units).collect();
    String::from_utf16_lossy(&units)
}

const DEFAULT_AVATAR_EMOJI: &str = "\u{2600}\u{FE0F}";

fn string_value(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str)
}

/// Mirrors `parseName`: non-string or blank-after-trim is `None`, otherwise
/// the trimmed value truncated to 80 UTF-16 units.
fn parse_name(value: Option<&Value>) -> Option<String> {
    let trimmed = js_trim(string_value(value)?);
    if trimmed.is_empty() {
        None
    } else {
        Some(js_slice(trimmed, 80))
    }
}

/// Mirrors `parseDescription`: non-string or blank-after-trim stores SQL NULL,
/// otherwise the trimmed value truncated to 600 UTF-16 units.
fn parse_description(value: Option<&Value>) -> Option<String> {
    let trimmed = js_trim(string_value(value)?);
    if trimmed.is_empty() {
        None
    } else {
        Some(js_slice(trimmed, 600))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AvatarMode {
    Emoji,
    Url,
}

impl AvatarMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Emoji => "emoji",
            Self::Url => "url",
        }
    }
}

/// Mirrors `parseAvatarMode`: only the exact string `"url"` selects URL mode;
/// everything else (missing, non-string, `"URL"`, `" url"`) is emoji mode.
fn parse_avatar_mode(value: Option<&Value>) -> AvatarMode {
    if string_value(value) == Some("url") {
        AvatarMode::Url
    } else {
        AvatarMode::Emoji
    }
}

/// Mirrors `parseAvatarEmoji`: non-string or blank-after-trim falls back to
/// the default emoji; otherwise trimmed and truncated to 16 UTF-16 units.
fn parse_avatar_emoji(value: Option<&Value>) -> String {
    match string_value(value) {
        Some(text) => {
            let trimmed = js_trim(text);
            if trimmed.is_empty() {
                DEFAULT_AVATAR_EMOJI.into()
            } else {
                js_slice(trimmed, 16)
            }
        }
        None => DEFAULT_AVATAR_EMOJI.into(),
    }
}

// ---------------------------------------------------------------------------
// Avatar URL validation (lib/api/validate.ts `isValidAvatarUrl`)
// ---------------------------------------------------------------------------

const CAPS_AVATAR_HTTPS_URL: usize = 2_048;
const AVATAR_DATA_URL_MAX: usize = 600_000;
const DATA_URL_PREFIXES: [&str; 5] = [
    "data:image/png;base64,",
    "data:image/jpeg;base64,",
    "data:image/webp;base64,",
    "data:image/gif;base64,",
    "data:image/avif;base64,",
];

/// Mirrors `parseAvatarUrl`: non-string or blank-after-trim stores SQL NULL;
/// a trimmed value is kept only when `isValidAvatarUrl` accepts it.
fn parse_avatar_url(value: Option<&Value>) -> Option<String> {
    let trimmed = js_trim(string_value(value)?);
    if trimmed.is_empty() {
        None
    } else if is_valid_avatar_url(trimmed) {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

/// Mirrors `isValidAvatarUrl`. Lengths are JS lengths (UTF-16 units). The
/// data-URL branch intentionally matches TS exactly: a recognised prefix plus
/// the length cap — the base64 payload itself is not decoded or validated.
fn is_valid_avatar_url(value: &str) -> bool {
    if js_len(value) <= CAPS_AVATAR_HTTPS_URL && value.starts_with("https://") {
        return is_valid_https_url(value);
    }
    if js_len(value) <= AVATAR_DATA_URL_MAX
        && DATA_URL_PREFIXES
            .iter()
            .any(|prefix| value.starts_with(prefix))
    {
        return true;
    }
    false
}

/// Approximation of the WHATWG URL parse behind JS `new URL(value)` +
/// `protocol === 'https:'`, limited to what this gate can observe: a
/// parseable authority (non-empty host, valid port, valid bracketed IPv6)
/// with a domain host free of forbidden code points. The WHATWG parser first
/// removes all TAB/CR/LF characters and, for special schemes, treats extra
/// `/`/`\` before the authority as separators; both quirks are preserved.
fn is_valid_https_url(value: &str) -> bool {
    let cleaned: String = value
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    let Some(rest) = cleaned.strip_prefix("https://") else {
        return false;
    };
    let rest = rest.trim_start_matches(['/', '\\']);
    let authority_end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return false;
    }
    // Userinfo (everything up to the last '@') is percent-encoded by the URL
    // parser and never fails it; only the hostport after it must be valid.
    let hostport = authority.rsplit('@').next().unwrap_or(authority);
    if hostport.is_empty() {
        return false;
    }
    if let Some(bracketed) = hostport.strip_prefix('[') {
        let Some(close) = bracketed.find(']') else {
            return false;
        };
        if bracketed[..close].parse::<std::net::Ipv6Addr>().is_err() {
            return false;
        }
        let after = &bracketed[close + 1..];
        return match after.strip_prefix(':') {
            None => after.is_empty(),
            Some(port) => valid_port(port),
        };
    }
    let (host, port) = match hostport.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (hostport, None),
    };
    if let Some(port) = port
        && !valid_port(port)
    {
        return false;
    }
    valid_host(host)
}

/// WHATWG ports: empty is allowed, otherwise ASCII digits with value <= 65535.
fn valid_port(port: &str) -> bool {
    if port.is_empty() {
        return true;
    }
    port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u32>().map(|n| n <= 65_535).unwrap_or(false)
}

/// Hosts are percent-decoded before domain validation, so an encoded space or
/// separator (`exam%20ple.com`) must be rejected just like a literal one.
fn valid_host(host: &str) -> bool {
    let Some(decoded) = percent_decode(host) else {
        return false;
    };
    !decoded.is_empty()
        && decoded.chars().all(|c| {
            c > ' '
                && c != '\u{7F}'
                && !matches!(
                    c,
                    '#' | '%'
                        | '/'
                        | ':'
                        | '<'
                        | '>'
                        | '?'
                        | '@'
                        | '['
                        | '\\'
                        | ']'
                        | '^'
                        | '|'
                        | '"'
                )
        })
}

fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 3 <= bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(byte) = hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                decoded.push(byte);
                i += 3;
                continue;
            }
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(decoded).ok()
}

// ---------------------------------------------------------------------------
// Responses (wire shapes mirror the TS `ok(...)` payloads exactly)
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProfileResponse {
    id: String,
    name: String,
    email: String,
    description: Option<String>,
    account_type: String,
    avatar_mode: Option<String>,
    avatar_emoji: Option<String>,
    avatar_url: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdatedProfileResponse {
    id: String,
    name: String,
    email: String,
    description: Option<String>,
    account_type: String,
    avatar_mode: Option<String>,
    avatar_emoji: Option<String>,
    avatar_url: Option<String>,
    // Rendered in SQL (UTC, milliseconds) so no chrono decode is needed here.
    updated_at: String,
}

type ProfileColumns = (
    String,
    String,
    String,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);

type UpdatedProfileColumns = (
    String,
    String,
    String,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
);

// GET /api/account/profile
async fn get_profile(State(pool): State<PgPool>, headers: HeaderMap) -> Result<Response, ApiError> {
    let owner = identity(&pool, &headers).await?.system_id;

    let row: Option<ProfileColumns> = sqlx::query_as(
        "SELECT id, name, email, description, account_type, avatar_mode,
                avatar_emoji, avatar_url
         FROM systems WHERE id = $1",
    )
    .bind(&owner)
    .fetch_optional(&pool)
    .await
    .map_err(|_| ApiError::from(StatusCode::SERVICE_UNAVAILABLE))?;

    let Some((id, name, email, description, account_type, avatar_mode, avatar_emoji, avatar_url)) =
        row
    else {
        return Err(ApiError(StatusCode::NOT_FOUND, "Account not found.".into()));
    };

    Ok(success(
        StatusCode::OK,
        ProfileResponse {
            id,
            name,
            email,
            description,
            account_type,
            avatar_mode,
            avatar_emoji,
            avatar_url,
        },
    ))
}

// PUT /api/account/profile
// Body: { name, description?, avatarMode?, avatarEmoji?, avatarUrl? }
async fn update_profile(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    // Auth before body parsing, same order as requireAuth() in TS. The update
    // below is scoped to the session's system id only, so any id supplied in
    // the payload is ignored (existing-account privacy).
    let owner = identity(&pool, &headers).await?.system_id;

    let value: Value = serde_json::from_slice(&body)
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "Invalid JSON payload".into()))?;
    let Some(object) = value.as_object() else {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "JSON payload must be an object".into(),
        ));
    };

    let Some(name) = parse_name(object.get("name")) else {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Name is required.".into(),
        ));
    };

    let avatar_mode = parse_avatar_mode(object.get("avatarMode"));
    let avatar_emoji = parse_avatar_emoji(object.get("avatarEmoji"));
    let avatar_url = parse_avatar_url(object.get("avatarUrl"));

    if avatar_mode == AvatarMode::Url && avatar_url.is_none() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Please provide a valid image URL for URL avatar mode.".into(),
        ));
    }

    let description = parse_description(object.get("description"));

    let row: Option<UpdatedProfileColumns> = sqlx::query_as(
        "UPDATE systems
         SET name = $2, description = $3, avatar_mode = $4, avatar_emoji = $5,
             avatar_url = $6, updated_at = now() AT TIME ZONE 'UTC'
         WHERE id = $1
         RETURNING id, name, email, description, account_type, avatar_mode,
                   avatar_emoji, avatar_url,
                   to_char(updated_at, 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS updated_at",
    )
    .bind(&owner)
    .bind(name)
    .bind(description)
    .bind(avatar_mode.as_str())
    .bind(avatar_emoji)
    .bind(avatar_url)
    .fetch_optional(&pool)
    .await
    .map_err(|_| ApiError::from(StatusCode::SERVICE_UNAVAILABLE))?;

    let Some((
        id,
        name,
        email,
        description,
        account_type,
        avatar_mode,
        avatar_emoji,
        avatar_url,
        updated_at,
    )) = row
    else {
        return Err(ApiError(StatusCode::NOT_FOUND, "Account not found.".into()));
    };

    Ok(success(
        StatusCode::OK,
        UpdatedProfileResponse {
            id,
            name,
            email,
            description,
            account_type,
            avatar_mode,
            avatar_emoji,
            avatar_url,
            updated_at,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use axum::response::IntoResponse;
    use serde_json::json;
    use sqlx::postgres::PgPoolOptions;

    #[test]
    fn js_trim_uses_the_js_whitespace_set() {
        // NBSP, ZWNBSP (U+FEFF) and ideographic space are JS whitespace.
        assert_eq!(js_trim("\u{FEFF}\u{00A0} Nova \u{3000}"), "Nova");
        // U+0085 NEXT LINE is White_Space for Rust but NOT trimmed by JS.
        assert_eq!(js_trim("\u{0085}x\u{0085}"), "\u{0085}x\u{0085}");
        // Zero-width space is not JS whitespace either.
        assert_eq!(js_trim("\u{200B}x\u{200B}"), "\u{200B}x\u{200B}");
    }

    #[test]
    fn name_truncates_in_utf16_units_and_rejects_blank() {
        // 50 astral emoji = 100 UTF-16 units; JS slice(0, 80) keeps 40.
        let value = Value::String(format!("  {}  ", "\u{1F600}".repeat(50)));
        assert_eq!(parse_name(Some(&value)).unwrap(), "\u{1F600}".repeat(40));

        let blank = Value::String("\u{00A0} \t ".into());
        assert_eq!(parse_name(Some(&blank)), None);
        assert_eq!(parse_name(Some(&json!(42))), None);
        assert_eq!(parse_name(None), None);
    }

    #[test]
    fn description_truncates_and_blank_stores_null() {
        let value = Value::String("\u{1F600}".repeat(301));
        assert_eq!(
            parse_description(Some(&value)).unwrap(),
            "\u{1F600}".repeat(300)
        );

        let blank = Value::String("   ".into());
        assert_eq!(parse_description(Some(&blank)), None);
        assert_eq!(parse_description(Some(&Value::Null)), None);
        assert_eq!(parse_description(None), None);
    }

    #[test]
    fn avatar_mode_requires_exact_url_string() {
        assert_eq!(parse_avatar_mode(Some(&json!("url"))), AvatarMode::Url);
        assert_eq!(parse_avatar_mode(Some(&json!("emoji"))), AvatarMode::Emoji);
        assert_eq!(parse_avatar_mode(Some(&json!("URL"))), AvatarMode::Emoji);
        assert_eq!(parse_avatar_mode(Some(&json!(" url"))), AvatarMode::Emoji);
        assert_eq!(parse_avatar_mode(Some(&json!(true))), AvatarMode::Emoji);
        assert_eq!(parse_avatar_mode(None), AvatarMode::Emoji);
    }

    #[test]
    fn avatar_emoji_defaults_and_truncates_in_utf16_units() {
        assert_eq!(parse_avatar_emoji(None), DEFAULT_AVATAR_EMOJI);
        assert_eq!(parse_avatar_emoji(Some(&json!(42))), DEFAULT_AVATAR_EMOJI);
        assert_eq!(
            parse_avatar_emoji(Some(&json!(" \u{00A0} "))),
            DEFAULT_AVATAR_EMOJI
        );
        // 9 astral emoji = 18 units; slice(0, 16) keeps 8.
        let value = Value::String("\u{1F319}".repeat(9));
        assert_eq!(parse_avatar_emoji(Some(&value)), "\u{1F319}".repeat(8));
    }

    #[test]
    fn avatar_url_accepts_https_and_allowlisted_data_urls() {
        assert!(is_valid_avatar_url("https://example.com/avatar.png"));
        assert!(is_valid_avatar_url(
            "https://user:pass@example.com:8080/a/avatar.png?v=1#frag"
        ));
        assert!(is_valid_avatar_url("https://[::1]/avatar.png"));
        assert!(is_valid_avatar_url(
            "https://m\u{00FC}nchen.example/avatar.png"
        ));

        for prefix in DATA_URL_PREFIXES {
            assert!(is_valid_avatar_url(&format!("{prefix}AAAA")), "{prefix}");
        }
        // TS matches the prefix only; an empty payload still matches.
        assert!(is_valid_avatar_url("data:image/png;base64,"));
    }

    #[test]
    fn avatar_url_rejects_everything_else() {
        for url in [
            "http://example.com/avatar.png",
            "HTTPS://example.com/avatar.png",
            "https://",
            "https://example.com:99999/avatar.png",
            "https://example.com:abc/avatar.png",
            "https://exa mple.com/avatar.png",
            "https://exam%20ple.com/avatar.png",
            "https://[invalid]/avatar.png",
            "javascript:alert(1)",
            "data:text/html;base64,PHNjcmlwdD5hbGVydCgxKTwvc2NyaXB0Pg==",
            "data:image/jpg;base64,AAAA",
            "data:image/PNG;base64,AAAA",
            "data:image/png;base64",
            "data:image/svg+xml;base64,AAAA",
            "//example.com/avatar.png",
            "example.com/avatar.png",
        ] {
            assert!(!is_valid_avatar_url(url), "{url}");
        }
    }

    #[test]
    fn avatar_url_caps_use_js_length() {
        let https_prefix = "https://example.com/";
        let exactly_max = format!("{https_prefix}{}", "a".repeat(2_048 - https_prefix.len()));
        assert_eq!(js_len(&exactly_max), 2_048);
        assert!(is_valid_avatar_url(&exactly_max));
        assert!(!is_valid_avatar_url(&format!("{exactly_max}a")));

        let data_prefix = "data:image/png;base64,";
        let exactly_max = format!("{data_prefix}{}", "a".repeat(600_000 - data_prefix.len()));
        assert!(is_valid_avatar_url(&exactly_max));
        assert!(!is_valid_avatar_url(&format!("{exactly_max}a")));
    }

    #[test]
    fn parse_avatar_url_trims_then_validates() {
        assert_eq!(
            parse_avatar_url(Some(&json!("  https://example.com/a.png  "))),
            Some("https://example.com/a.png".into())
        );
        assert_eq!(
            parse_avatar_url(Some(&json!("http://example.com/a.png"))),
            None
        );
        assert_eq!(parse_avatar_url(Some(&json!("   "))), None);
        assert_eq!(parse_avatar_url(Some(&json!(42))), None);
        assert_eq!(parse_avatar_url(None), None);
    }

    #[test]
    fn response_serializes_to_ts_contract() {
        let get = ProfileResponse {
            id: "sys-1".into(),
            name: "My system".into(),
            email: "a@sample.test".into(),
            description: None,
            account_type: "system".into(),
            avatar_mode: Some("emoji".into()),
            avatar_emoji: Some(DEFAULT_AVATAR_EMOJI.into()),
            avatar_url: None,
        };
        assert_eq!(
            serde_json::to_value(&get).unwrap(),
            json!({
                "id": "sys-1",
                "name": "My system",
                "email": "a@sample.test",
                "description": null,
                "accountType": "system",
                "avatarMode": "emoji",
                "avatarEmoji": DEFAULT_AVATAR_EMOJI,
                "avatarUrl": null
            })
        );

        let put = UpdatedProfileResponse {
            id: "sys-1".into(),
            name: "My system".into(),
            email: "a@sample.test".into(),
            description: Some("About".into()),
            account_type: "system".into(),
            avatar_mode: Some("url".into()),
            avatar_emoji: Some(DEFAULT_AVATAR_EMOJI.into()),
            avatar_url: Some("https://example.com/a.png".into()),
            updated_at: "2026-01-02T03:04:05.123Z".into(),
        };
        let value = serde_json::to_value(&put).unwrap();
        assert_eq!(value["updatedAt"], "2026-01-02T03:04:05.123Z");
        assert_eq!(value["description"], "About");
    }

    #[tokio::test]
    async fn unauthenticated_requests_get_401_before_body_parsing() {
        // Lazy pool: identity() rejects the missing cookie before any query,
        // so this runs without a database (same order as requireAuth in TS).
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://invalid.invalid/db")
            .unwrap();
        let get_response = get_profile(State(pool.clone()), HeaderMap::new())
            .await
            .err()
            .unwrap()
            .into_response();
        assert_eq!(get_response.status(), StatusCode::UNAUTHORIZED);

        let put_response = update_profile(
            State(pool),
            HeaderMap::new(),
            Bytes::from_static(b"not json"),
        )
        .await
        .err()
        .unwrap()
        .into_response();
        assert_eq!(put_response.status(), StatusCode::UNAUTHORIZED);
        let json: Value =
            serde_json::from_slice(&to_bytes(put_response.into_body(), 4096).await.unwrap())
                .unwrap();
        assert_eq!(json, json!({"success": false, "error": "Unauthorized"}));
    }

    #[tokio::test]
    #[ignore = "requires disposable PostgreSQL in SOLARA_AUTH_TEST_DB"]
    async fn profile_only_accesses_the_session_account() {
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect(&std::env::var("SOLARA_AUTH_TEST_DB").unwrap())
            .await
            .unwrap();
        sqlx::raw_sql(
            "CREATE TEMP TABLE systems (id text primary key, name text, email text, description text, account_type text, avatar_mode text, avatar_emoji text, avatar_url text, updated_at timestamp, suspended_at timestamptz);
             CREATE TEMP TABLE rust_sessions (token_digest bytea, system_id text, expires_at timestamptz);
             INSERT INTO systems (id, name, email, description, account_type, avatar_mode, avatar_emoji, avatar_url, updated_at) VALUES
               ('a', 'Alice', 'a@example.test', 'old desc', 'system', 'emoji', '\u{1F319}', 'https://old.example.test/a.png', '2026-01-01 00:00:00'),
               ('b', 'Bob', 'b@example.test', NULL, 'singlet', 'emoji', '\u{2B50}', NULL, '2026-01-01 00:00:00')",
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
        for (token, system_id) in [
            ("00".repeat(32), "a"),
            ("11".repeat(32), "b"),
            ("22".repeat(32), "c"),
        ] {
            sqlx::query("INSERT INTO rust_sessions VALUES ($1, $2, now() + interval '1 hour')")
                .bind(solara_auth::session_digest(&token).unwrap().to_vec())
                .bind(system_id)
                .execute(&pool)
                .await
                .unwrap();
        }
        let headers_a = headers_for(&"00".repeat(32));
        let headers_b = headers_for(&"11".repeat(32));
        let headers_missing = headers_for(&"22".repeat(32));

        async fn body_json(response: Response) -> (StatusCode, Value) {
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
            (status, serde_json::from_slice(&bytes).unwrap())
        }

        // GET returns only the session account, with nullable fields as null
        // and no updatedAt key.
        let (status, body) = body_json(
            get_profile(State(pool.clone()), headers_a.clone())
                .await
                .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            json!({
                "success": true,
                "data": {
                    "id": "a",
                    "name": "Alice",
                    "email": "a@example.test",
                    "description": "old desc",
                    "accountType": "system",
                    "avatarMode": "emoji",
                    "avatarEmoji": "\u{1F319}",
                    "avatarUrl": "https://old.example.test/a.png"
                }
            })
        );

        let (status, body) = body_json(
            get_profile(State(pool.clone()), headers_b.clone())
                .await
                .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["id"], "b");
        assert_eq!(body["data"]["description"], Value::Null);
        assert_eq!(body["data"]["avatarUrl"], Value::Null);

        // PUT as A: payload ids pointing at B are ignored, fields are trimmed,
        // a blank description stores NULL, updatedAt is an ISO-Z string.
        let payload = json!({
            "id": "b",
            "systemId": "b",
            "name": "  Alicia \u{2600}\u{FE0F}  ",
            "description": "   ",
            "avatarMode": "url",
            "avatarUrl": " https://cdn.example.test/new.webp ",
            "avatarEmoji": "\u{1F680}\u{1F680}\u{1F680}"
        })
        .to_string();
        let (status, body) = body_json(
            update_profile(State(pool.clone()), headers_a.clone(), Bytes::from(payload))
                .await
                .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["id"], "a");
        assert_eq!(body["data"]["name"], "Alicia \u{2600}\u{FE0F}");
        assert_eq!(body["data"]["description"], Value::Null);
        assert_eq!(body["data"]["avatarMode"], "url");
        assert_eq!(
            body["data"]["avatarUrl"],
            "https://cdn.example.test/new.webp"
        );
        assert_eq!(body["data"]["avatarEmoji"], "\u{1F680}\u{1F680}\u{1F680}");
        assert!(body["data"]["updatedAt"].as_str().unwrap().ends_with('Z'));

        // B is completely untouched by A's update.
        assert_eq!(
            sqlx::query_scalar::<_, String>("SELECT name FROM systems WHERE id = 'b'")
                .fetch_one(&pool)
                .await
                .unwrap(),
            "Bob"
        );
        assert_eq!(
            sqlx::query_scalar::<_, Option<String>>(
                "SELECT avatar_url FROM systems WHERE id = 'b'"
            )
            .fetch_one(&pool)
            .await
            .unwrap(),
            None
        );
        assert_eq!(
            sqlx::query_scalar::<_, Option<String>>(
                "SELECT description FROM systems WHERE id = 'a'"
            )
            .fetch_one(&pool)
            .await
            .unwrap(),
            None
        );

        // Emoji mode with a non-https URL: accepted request, URL stored NULL,
        // missing emoji falls back to the default.
        let payload = json!({
            "name": "Alicia2",
            "description": "  hello  ",
            "avatarMode": "emoji",
            "avatarUrl": "http://insecure.example.test/x.png"
        })
        .to_string();
        let (status, body) = body_json(
            update_profile(State(pool.clone()), headers_a.clone(), Bytes::from(payload))
                .await
                .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["avatarUrl"], Value::Null);
        assert_eq!(body["data"]["avatarEmoji"], DEFAULT_AVATAR_EMOJI);
        assert_eq!(body["data"]["description"], "hello");

        // URL mode without a valid URL rejects and changes nothing.
        let payload = json!({
            "name": "ShouldNotApply",
            "avatarMode": "url",
            "avatarUrl": "data:text/html;base64,AAAA"
        })
        .to_string();
        let (status, body) = body_json(
            update_profile(State(pool.clone()), headers_a.clone(), Bytes::from(payload))
                .await
                .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            body,
            json!({
                "success": false,
                "error": "Please provide a valid image URL for URL avatar mode."
            })
        );
        assert_eq!(
            sqlx::query_scalar::<_, String>("SELECT name FROM systems WHERE id = 'a'")
                .fetch_one(&pool)
                .await
                .unwrap(),
            "Alicia2"
        );

        // Wire errors: blank name, malformed JSON, non-object JSON.
        for (payload, error) in [
            (json!({"name": "   "}).to_string(), "Name is required."),
            ("not json".to_string(), "Invalid JSON payload"),
            (json!([1, 2]).to_string(), "JSON payload must be an object"),
        ] {
            let (status, body) = body_json(
                update_profile(State(pool.clone()), headers_a.clone(), Bytes::from(payload))
                    .await
                    .into_response(),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_eq!(body, json!({"success": false, "error": error}));
        }

        // A session whose account row is gone fails authentication itself
        // (identity joins systems), so both verbs answer 401 before any query.
        let (status, body) = body_json(
            get_profile(State(pool.clone()), headers_missing.clone())
                .await
                .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(
            body,
            json!({"success": false, "error": "Unauthorized"})
        );

        let payload = json!({"name": "Cee", "avatarMode": "emoji"}).to_string();
        let (status, body) = body_json(
            update_profile(State(pool.clone()), headers_missing, Bytes::from(payload))
                .await
                .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(
            body,
            json!({"success": false, "error": "Unauthorized"})
        );
    }
}
