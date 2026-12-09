//! POST /api/integrations/member-sync, mirroring
//! `app/api/integrations/member-sync/route.ts`: preview-by-default sync
//! (import and export directions) against PluralKit v2, with the persisted
//! integration token from `system_integrations`, a durable 3-per-10-minutes
//! per-system rate limit, and the TS response envelopes.
//!
//! All PluralKit HTTP traffic goes through the [`PluralKitClient`] seam:
//! production uses [`ReqwestPluralKitClient`]; tests stub the trait and never
//! touch the network. Planning and database application live in
//! `solara_store::member_sync`.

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
    routing::post,
};
use serde_json::{Map, Value, json};
use solara_store::member_sync::{
    self, ExistingLink, ExportAction, IntegrationTokenSecrets, MemberSyncError,
};
use sqlx::PgPool;
use std::future::Future;
use std::time::{Duration, Instant};

pub const MAX_PREVIEW_OPERATIONS: usize = 60;

const PLURALKIT_BASE_URL: &str = "https://api.pluralkit.me/v2";
pub(crate) const PLURALKIT_REQUEST_TIMEOUT_MS: u64 = 8_000;
/// Message mapped from a reqwest timeout by [`ReqwestPluralKitClient`];
/// `pk_front_sync` matches on it to recover the TS `provider_timeout`
/// outcome (the seam carries no dedicated timeout variant).
pub(crate) const PLURALKIT_TIMEOUT_MESSAGE: &str =
    "PluralKit took too long to respond. Please try again in a moment.";
const SOLARA_USER_AGENT: &str = "SolaraPlural/0.1 (https://solara-plural.vercel.app; member-sync)";
// Export budget from the TS route: sequential writes (PluralKit rate-limits
// at ~2 req/s) under a wall-clock ceiling and a per-run operation cap.
const EXPORT_BUDGET_MS: u128 = 45_000;
const EXPORT_MAX_OPERATIONS: usize = 100;

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/integrations/member-sync", post(sync_members))
}

/// A PluralKit failure with an HTTP status, mirroring TS `RemoteSyncError`.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteSyncError {
    pub status: u16,
    pub message: String,
}

/// Failures from a [`PluralKitClient`] call. `Transport` covers non-timeout
/// transport errors, which TS rethrows into its generic 500 handler.
#[derive(Debug, Clone, PartialEq)]
pub enum PluralKitError {
    Remote(RemoteSyncError),
    Transport,
}

/// The PluralKit HTTP seam. Paths are relative to the v2 base URL.
/// RPITIT signatures keep the trait object-safe for a future boxed client.
#[allow(clippy::manual_async_fn)]
pub trait PluralKitClient: Send + Sync {
    fn get_json<'a>(
        &'a self,
        token: String,
        path: String,
    ) -> impl Future<Output = Result<Value, PluralKitError>> + Send + 'a;
    fn send_json<'a>(
        &'a self,
        token: String,
        method: &'static str,
        path: String,
        body: Value,
    ) -> impl Future<Output = Result<Value, PluralKitError>> + Send + 'a;
}

/// Production client: reqwest with an 8s per-request timeout (the TS
/// `AbortController` budget), `Authorization: <token>` (no Bearer prefix),
/// and the Solara user agent.
pub struct ReqwestPluralKitClient {
    client: reqwest::Client,
}

impl ReqwestPluralKitClient {
    pub fn new() -> Result<Self, PluralKitError> {
        reqwest::Client::builder()
            .build()
            .map(|client| Self { client })
            .map_err(|_| PluralKitError::Transport)
    }

    async fn request(
        &self,
        token: String,
        method: &'static str,
        path: String,
        body: Option<Value>,
        write: bool,
    ) -> Result<Value, PluralKitError> {
        let url = format!("{PLURALKIT_BASE_URL}{path}");
        let method = reqwest::Method::from_bytes(method.as_bytes())
            .map_err(|_| PluralKitError::Transport)?;
        let authorization = reqwest::header::HeaderValue::from_str(&token)
            .map_err(|_| PluralKitError::Transport)?;
        let mut builder = self
            .client
            .request(method, url)
            .timeout(Duration::from_millis(PLURALKIT_REQUEST_TIMEOUT_MS))
            .header(reqwest::header::AUTHORIZATION, authorization)
            .header(reqwest::header::USER_AGENT, SOLARA_USER_AGENT)
            .header(reqwest::header::ACCEPT, "application/json");
        if write {
            builder = builder.header(reqwest::header::CONTENT_TYPE, "application/json");
        }
        if let Some(body) = &body {
            let encoded = serde_json::to_string(body).map_err(|_| PluralKitError::Transport)?;
            builder = builder.body(encoded);
        }
        let response = builder.send().await.map_err(|error| {
            if error.is_timeout() {
                PluralKitError::Remote(RemoteSyncError {
                    status: 504,
                    message: PLURALKIT_TIMEOUT_MESSAGE.to_owned(),
                })
            } else {
                PluralKitError::Transport
            }
        })?;
        let status = response.status();
        let text = response.text().await.map_err(|error| {
            if error.is_timeout() {
                PluralKitError::Remote(RemoteSyncError {
                    status: 504,
                    message: PLURALKIT_TIMEOUT_MESSAGE.to_owned(),
                })
            } else {
                PluralKitError::Transport
            }
        })?;
        let parsed = parse_remote_body(&text);
        if !status.is_success() {
            let code = status.as_u16();
            return Err(PluralKitError::Remote(if write {
                write_error(code, &parsed)
            } else {
                get_error(code, &parsed)
            }));
        }
        if status.as_u16() == 204 || text.is_empty() {
            return Ok(Value::Null);
        }
        Ok(parsed)
    }
}

#[allow(clippy::manual_async_fn)]
impl PluralKitClient for ReqwestPluralKitClient {
    fn get_json<'a>(
        &'a self,
        token: String,
        path: String,
    ) -> impl Future<Output = Result<Value, PluralKitError>> + Send + 'a {
        async move { self.request(token, "GET", path, None, false).await }
    }

    fn send_json<'a>(
        &'a self,
        token: String,
        method: &'static str,
        path: String,
        body: Value,
    ) -> impl Future<Output = Result<Value, PluralKitError>> + Send + 'a {
        async move { self.request(token, method, path, Some(body), true).await }
    }
}

/// Mirror `remoteJson` error mapping.
fn get_error(status: u16, body: &Value) -> RemoteSyncError {
    let message = match status {
        401 => "The integration token was rejected. Check the token and permissions.".to_owned(),
        403 => {
            "This token cannot read those members. Check privacy and token permissions.".to_owned()
        }
        429 => match member_sync::read_retry_after(body) {
            Some(retry_after) => {
                format!("The provider rate limited this sync. Try again after {retry_after}.")
            }
            None => "The provider rate limited this sync. Please try again in a moment.".to_owned(),
        },
        _ => member_sync::read_remote_message(body)
            .unwrap_or_else(|| format!("Provider request failed with HTTP {status}.")),
    };
    RemoteSyncError { status, message }
}

/// Mirror `remoteJsonWithBody` error mapping (POST/PUT export writes).
fn write_error(status: u16, body: &Value) -> RemoteSyncError {
    let message = if status == 429 {
        match member_sync::read_retry_after(body) {
            Some(retry_after) => format!("PluralKit rate limited. Try again after {retry_after}."),
            None => "PluralKit rate limited. Please try again.".to_owned(),
        }
    } else {
        member_sync::read_remote_message(body)
            .unwrap_or_else(|| format!("PluralKit request failed with HTTP {status}."))
    };
    RemoteSyncError { status, message }
}

fn parse_remote_body(text: &str) -> Value {
    if text.is_empty() {
        return Value::Null;
    }
    serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned()))
}

/// Failures inside a sync run, mapped to the TS `err(...)` responses by the
/// handler: provider errors keep their status/message, a missing integration
/// schema is the 503 readiness message, everything else is the generic 500.
#[derive(Debug)]
enum SyncFailure {
    BadRequest(String),
    Remote(RemoteSyncError),
    MissingSchema,
    Internal,
}

impl From<RemoteSyncError> for SyncFailure {
    fn from(error: RemoteSyncError) -> Self {
        Self::Remote(error)
    }
}

impl From<PluralKitError> for SyncFailure {
    fn from(error: PluralKitError) -> Self {
        match error {
            PluralKitError::Remote(remote) => Self::Remote(remote),
            PluralKitError::Transport => Self::Internal,
        }
    }
}

impl From<MemberSyncError> for SyncFailure {
    fn from(error: MemberSyncError) -> Self {
        match error {
            MemberSyncError::ConflictingLinks => Self::Remote(RemoteSyncError {
                status: 409,
                message:
                    "This sync found conflicting existing integration links. Nothing was changed."
                        .to_owned(),
            }),
            MemberSyncError::Crypto(_) => Self::Internal,
            MemberSyncError::Database(error)
                if member_sync::is_missing_integration_schema(&error) =>
            {
                Self::MissingSchema
            }
            MemberSyncError::Database(_) => Self::Internal,
        }
    }
}

fn sync_failure_to_api(error: SyncFailure) -> ApiError {
    match error {
        SyncFailure::BadRequest(message) => ApiError(StatusCode::BAD_REQUEST, message),
        SyncFailure::Remote(remote) => {
            let status = StatusCode::from_u16(remote.status)
                .unwrap_or(StatusCode::BAD_GATEWAY);
            ApiError(status, remote.message)
        }
        SyncFailure::MissingSchema => ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "PluralKit sync is not ready in this environment. Run database migrations before using integrations."
                .to_owned(),
        ),
        SyncFailure::Internal => ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Sync failed before anything was changed. Please try again.".to_owned(),
        ),
    }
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

/// Durable fixed-window limiter mirroring the TS route
/// (`member-sync:{systemId}`, 3 per 10 minutes).
async fn consume_sync_limit(pool: &PgPool, system_id: &str) -> Result<(), ApiError> {
    let key = format!("member-sync:{system_id}");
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
    if count > 3 {
        return Err(ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            format!("Too many sync runs. Try again in {}s.", retry_after.max(1)),
        ));
    }
    Ok(())
}

// POST /api/integrations/member-sync — body { provider, token?, apply?, options?, direction? }
async fn sync_members(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let system_id = identity(&pool, &headers).await?.system_id;
    consume_sync_limit(&pool, &system_id).await?;
    let payload = parse_record(&body)?;
    let client = ReqwestPluralKitClient::new().map_err(|error| match error {
        PluralKitError::Remote(remote) => sync_failure_to_api(SyncFailure::Remote(remote)),
        PluralKitError::Transport => sync_failure_to_api(SyncFailure::Internal),
    })?;
    let data = run_sync(&pool, &client, &system_id, &payload)
        .await
        .map_err(sync_failure_to_api)?;
    Ok(success(StatusCode::OK, data))
}

#[derive(Debug)]
struct FetchedRemote {
    remote_system_id: Option<String>,
    external_members: Vec<member_sync::ExternalMember>,
    front_ids: Vec<String>,
    front_started_at: Option<member_sync::FrontTimestamp>,
}

async fn fetch_external_members<C: PluralKitClient>(
    client: &C,
    token: &str,
    include_front_state: bool,
) -> Result<FetchedRemote, SyncFailure> {
    let system = client
        .get_json(token.to_owned(), "/systems/@me".to_owned())
        .await?;
    let raw_members = client
        .get_json(token.to_owned(), "/systems/@me/members".to_owned())
        .await?;
    let raw_front = if include_front_state {
        client
            .get_json(token.to_owned(), "/systems/@me/fronters".to_owned())
            .await?
    } else {
        Value::Array(Vec::new())
    };
    let external_members = member_sync::as_array(&raw_members)
        .iter()
        .map(member_sync::map_pluralkit_member)
        .filter(member_sync::is_external_member)
        .collect();
    let parsed_front = member_sync::parse_pluralkit_fronters(&raw_front);
    Ok(FetchedRemote {
        remote_system_id: member_sync::read_id(&system, &["uuid", "id"]),
        external_members,
        front_ids: parsed_front.external_ids,
        front_started_at: parsed_front.started_at,
    })
}

fn compact_import_operations(operations: &[member_sync::SyncOperation]) -> Vec<Value> {
    operations
        .iter()
        .take(MAX_PREVIEW_OPERATIONS)
        .map(|operation| {
            json!({
                "action": operation.action.as_str(),
                "provider": operation.provider.as_deref(),
                "externalId": operation.external_id.as_deref(),
                "externalSecondaryId": operation.external_secondary_id.as_deref(),
                "name": operation.name.as_deref(),
                "reason": operation.reason,
                "memberId": operation.member_id.as_deref(),
                "changedFields": operation.changed_fields,
            })
        })
        .collect()
}

fn compact_export_operations(operations: &[member_sync::ExportOperation]) -> Vec<Value> {
    operations
        .iter()
        .take(MAX_PREVIEW_OPERATIONS)
        .map(|operation| {
            json!({
                "action": operation.action.as_str(),
                "provider": operation.provider,
                "externalId": operation.external_id,
                // TS export operations never set a top-level
                // externalSecondaryId, so the compact preview shows null.
                "externalSecondaryId": None::<&str>,
                "name": operation.name,
                "reason": operation.reason,
                "memberId": operation.member_id.as_deref(),
                "changedFields": operation.changed_fields,
            })
        })
        .collect()
}

/// Mirror `applyExportToPluralKit`: sequential writes under the export
/// budget; a 404/405 from PluralKit skips that member, any other provider
/// failure aborts with the member/action context appended.
async fn apply_export<C: PluralKitClient>(
    pool: &PgPool,
    client: &C,
    system_id: &str,
    operations: &[member_sync::ExportOperation],
    token: &str,
    existing_links: &[ExistingLink],
) -> Result<(usize, usize), SyncFailure> {
    let started_at = Instant::now();
    let mut executed = 0usize;
    let mut skipped_for_budget = 0usize;

    for operation in operations {
        if operation.action == ExportAction::Skip {
            continue;
        }
        if executed >= EXPORT_MAX_OPERATIONS || started_at.elapsed().as_millis() > EXPORT_BUDGET_MS
        {
            skipped_for_budget += 1;
            continue;
        }
        executed += 1;

        let outcome: Result<(), SyncFailure> = async {
            match operation.action {
                ExportAction::Create => {
                    if let (Some(payload), Some(member_id)) =
                        (&operation.payload, &operation.member_id)
                    {
                        let body = client
                            .send_json(
                                token.to_owned(),
                                "POST",
                                "/systems/@me/members".to_owned(),
                                Value::Object(payload.clone()),
                            )
                            .await?;
                        let uuid = member_sync::read_id(&body, &["uuid", "id"]);
                        let short_id = body
                            .as_object()
                            .and_then(|object| object.get("id"))
                            .and_then(Value::as_str)
                            .map(str::to_owned);
                        if let Some(uuid) = uuid {
                            let secondary =
                                short_id.as_deref().filter(|short| *short != uuid.as_str());
                            member_sync::record_export_created_link(
                                pool,
                                system_id,
                                member_id,
                                &uuid,
                                secondary,
                                &operation.name,
                                existing_links,
                            )
                            .await?;
                        }
                    }
                }
                ExportAction::Update => {
                    if !operation.external_id.is_empty()
                        && let Some(patch) = &operation.patch
                        && !patch.is_empty()
                    {
                        client
                            .send_json(
                                token.to_owned(),
                                "PUT",
                                format!("/systems/@me/members/{}", operation.external_id),
                                Value::Object(patch.clone()),
                            )
                            .await?;
                        if operation.reason == "linked_by_name"
                            && let (Some(link), Some(member_id)) =
                                (&operation.link, &operation.member_id)
                        {
                            member_sync::insert_export_link(
                                pool,
                                system_id,
                                member_id,
                                &operation.external_id,
                                link.external_secondary_id.as_deref(),
                                &operation.name,
                            )
                            .await?;
                        }
                    }
                }
                ExportAction::Skip => {}
            }
            Ok(())
        }
        .await;

        match outcome {
            Ok(()) => {}
            Err(SyncFailure::Remote(remote)) if remote.status == 404 || remote.status == 405 => {
                continue;
            }
            Err(SyncFailure::Remote(remote)) => {
                return Err(SyncFailure::Remote(RemoteSyncError {
                    status: remote.status,
                    message: format!(
                        "{} (member: {}, action: {})",
                        remote.message,
                        operation.name,
                        operation.action.as_str()
                    ),
                }));
            }
            Err(other) => return Err(other),
        }
    }

    Ok((executed, skipped_for_budget))
}

async fn run_sync<C: PluralKitClient>(
    pool: &PgPool,
    client: &C,
    system_id: &str,
    body: &Map<String, Value>,
) -> Result<Value, SyncFailure> {
    if body.get("provider").and_then(Value::as_str) != Some(member_sync::PROVIDER_PLURALKIT) {
        return Err(SyncFailure::BadRequest(
            "Choose PluralKit before syncing.".to_owned(),
        ));
    }
    let provider = member_sync::PROVIDER_PLURALKIT;

    let secrets = IntegrationTokenSecrets::from_env();
    let provided_token = body
        .get("token")
        .and_then(Value::as_str)
        .map(solara_domain::trim_js)
        .unwrap_or_default()
        .to_owned();
    let persisted_token = if provided_token.is_empty() {
        member_sync::read_persisted_token(pool, &secrets, system_id, provider).await?
    } else {
        None
    };
    let token = if provided_token.is_empty() {
        persisted_token.unwrap_or_default()
    } else {
        provided_token.clone()
    };
    if token.is_empty() {
        return Err(SyncFailure::BadRequest(
            "Integration token is required. Add one in Settings or include it in the sync request."
                .to_owned(),
        ));
    }

    let apply = body.get("apply") == Some(&Value::Bool(true));
    let options = member_sync::sanitize_sync_options(body.get("options"));
    let direction_export = body.get("direction").and_then(Value::as_str) == Some("export");

    let existing_members = member_sync::load_members(pool, system_id).await?;
    let existing_links = member_sync::load_links(pool, system_id).await?;

    if !provided_token.is_empty() {
        member_sync::upsert_persisted_token(pool, &secrets, system_id, provider, &provided_token)
            .await?;
    }

    if direction_export {
        let local_members: Vec<member_sync::ExistingMember> = existing_members
            .iter()
            .filter(|member| member.is_archived == 0)
            .cloned()
            .collect();

        // Best-effort name dedupe against live PluralKit members; any fetch
        // failure just skips the dedupe (mirrors the TS try/catch).
        let mut pk_member_name_map: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        if let Ok(raw_pk_members) = client
            .get_json(token.clone(), "/systems/@me/members".to_owned())
            .await
        {
            for raw in member_sync::as_array(&raw_pk_members) {
                let Some(uuid) = member_sync::read_id(&raw, &["uuid", "id"]) else {
                    continue;
                };
                let pk_name = raw
                    .as_object()
                    .and_then(|object| object.get("name"))
                    .and_then(Value::as_str)
                    .map(|name| solara_domain::trim_js(name).to_lowercase())
                    .unwrap_or_default();
                if !pk_name.is_empty() {
                    pk_member_name_map.insert(pk_name, uuid);
                }
            }
        }

        let export_plan = member_sync::plan_export_to_pluralkit(
            &local_members,
            &existing_links,
            &pk_member_name_map,
        );

        let mut export_budget: Option<(usize, usize)> = None;
        if apply {
            export_budget = Some(
                apply_export(
                    pool,
                    client,
                    system_id,
                    &export_plan.operations,
                    &token,
                    &existing_links,
                )
                .await?,
            );
        }

        let mut data = json!({
            "provider": provider,
            "applied": apply,
            "direction": "export",
            "summary": serde_json::to_value(&export_plan.summary).unwrap_or(Value::Null),
            "operations": compact_export_operations(&export_plan.operations),
            "operationLimit": MAX_PREVIEW_OPERATIONS,
        });
        if let Some((executed, skipped_for_budget)) = export_budget
            && skipped_for_budget > 0
            && let Some(object) = data.as_object_mut()
        {
            object.insert(
                "exportBudget".to_owned(),
                json!({"executed": executed, "skippedForBudget": skipped_for_budget}),
            );
        }
        return Ok(data);
    }

    let remote = fetch_external_members(client, &token, apply).await?;
    let plan = member_sync::plan_member_sync(
        &existing_members,
        &existing_links,
        &remote.external_members,
        &options,
    );

    let front_sync = if apply {
        let result = member_sync::apply_import_sync(
            pool,
            system_id,
            &plan.operations,
            &remote.front_ids,
            remote.front_started_at,
        )
        .await?;
        serde_json::to_value(&result).unwrap_or(Value::Null)
    } else {
        Value::Null
    };

    Ok(json!({
        "provider": provider,
        "applied": apply,
        "direction": "import",
        "remoteSystemId": remote.remote_system_id,
        "summary": serde_json::to_value(&plan.summary).unwrap_or(Value::Null),
        "operations": compact_import_operations(&plan.operations),
        "operationLimit": MAX_PREVIEW_OPERATIONS,
        "frontSync": front_sync,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use axum::response::IntoResponse;
    use sqlx::postgres::PgPoolOptions;

    /// Canned PluralKit responses; no test in this module performs network
    /// I/O (the production client is never constructed here).
    struct StubClient {
        system: Value,
        members: Value,
        fronters: Value,
        members_error: Option<(u16, String)>,
    }

    impl StubClient {
        fn new() -> Self {
            Self {
                system: json!({"uuid": "sys-1", "id": "short-sys"}),
                members: json!([
                    {
                        "id": "abcde",
                        "uuid": "pk-uuid-a",
                        "name": "Aster",
                        "pronouns": "they/them",
                        "color": "A78BFA"
                    },
                    {"uuid": "pk-uuid-b"}
                ]),
                fronters: json!({
                    "timestamp": "2026-05-08T12:34:56.000Z",
                    "members": [
                        {"id": "abcde", "uuid": "pk-uuid-a"},
                        {"id": "abcde", "uuid": "pk-uuid-a"}
                    ]
                }),
                members_error: None,
            }
        }
    }

    #[allow(clippy::manual_async_fn)]
    impl PluralKitClient for StubClient {
        fn get_json<'a>(
            &'a self,
            _token: String,
            path: String,
        ) -> impl Future<Output = Result<Value, PluralKitError>> + Send + 'a {
            async move {
                match path.as_str() {
                    "/systems/@me" => Ok(self.system.clone()),
                    "/systems/@me/members" => match &self.members_error {
                        Some((status, message)) => Err(PluralKitError::Remote(RemoteSyncError {
                            status: *status,
                            message: message.clone(),
                        })),
                        None => Ok(self.members.clone()),
                    },
                    "/systems/@me/fronters" => Ok(self.fronters.clone()),
                    _ => Err(PluralKitError::Remote(RemoteSyncError {
                        status: 404,
                        message: "not found".to_owned(),
                    })),
                }
            }
        }

        fn send_json<'a>(
            &'a self,
            _token: String,
            _method: &'static str,
            _path: String,
            _body: Value,
        ) -> impl Future<Output = Result<Value, PluralKitError>> + Send + 'a {
            async move { Err(PluralKitError::Transport) }
        }
    }

    #[tokio::test]
    async fn fetch_maps_filters_members_and_parses_front() {
        let stub = StubClient::new();
        let remote = fetch_external_members(&stub, "pk-token", true)
            .await
            .expect("stub fetch succeeds");
        assert_eq!(remote.remote_system_id.as_deref(), Some("sys-1"));
        // The nameless second member is filtered by isExternalMember.
        assert_eq!(remote.external_members.len(), 1);
        let member = &remote.external_members[0];
        assert_eq!(member.provider.as_deref(), Some("pluralkit"));
        assert_eq!(member.external_id.as_deref(), Some("pk-uuid-a"));
        assert_eq!(member.external_secondary_id.as_deref(), Some("abcde"));
        assert_eq!(member.name.as_deref(), Some("Aster"));
        assert_eq!(member.color.as_deref(), Some("#a78bfa"));
        // Fronters dedupe by uuid, preserving order, with the switch time.
        assert_eq!(remote.front_ids, ["pk-uuid-a"]);
        assert_eq!(
            remote
                .front_started_at
                .map(|started| started.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()),
            Some("2026-05-08T12:34:56.000Z".to_owned())
        );
    }

    #[tokio::test]
    async fn fetch_propagates_provider_errors_as_remote() {
        let mut stub = StubClient::new();
        stub.members_error = Some((401, "unauthorized".to_owned()));
        match fetch_external_members(&stub, "bad-token", false).await {
            Err(SyncFailure::Remote(remote)) => {
                assert_eq!(remote.status, 401);
                assert_eq!(remote.message, "unauthorized");
            }
            other => panic!("expected Remote 401, got {other:?}"),
        }
    }

    #[test]
    fn error_mapping_matches_ts_messages() {
        let unauthorized = get_error(401, &Value::Null);
        assert_eq!(unauthorized.status, 401);
        assert_eq!(
            unauthorized.message,
            "The integration token was rejected. Check the token and permissions."
        );
        let limited = get_error(429, &json!({"retry_after": 1400}));
        assert_eq!(
            limited.message,
            "The provider rate limited this sync. Try again after 2 seconds."
        );
        let write_limited = write_error(429, &json!({"retry_after": 19}));
        assert_eq!(
            write_limited.message,
            "PluralKit rate limited. Try again after 19 ms."
        );
        let with_message = write_error(400, &json!({"message": "bad member"}));
        assert_eq!(with_message.message, "bad member");
        let fallback = write_error(500, &Value::Null);
        assert_eq!(fallback.message, "PluralKit request failed with HTTP 500.");
    }

    #[tokio::test]
    async fn unauthenticated_requests_get_401_before_body_parsing() {
        // Lazy pool: identity() rejects the missing cookie before any query
        // or body parsing, so this runs without a database or network.
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://invalid.invalid/db")
            .unwrap();
        let response = sync_members(
            State(pool),
            HeaderMap::new(),
            Bytes::from_static(b"not json"),
        )
        .await
        .into_response();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let json: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(json, json!({"success": false, "error": "Unauthorized"}));
    }
}
