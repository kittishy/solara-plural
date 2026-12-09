//! Deferred PluralKit front sync, mirroring
//! `lib/integrations/pluralkit-front-sync.js` (`createPluralKitFrontSync`)
//! and the `deferPluralKitFrontSync` wrapper in `app/api/front/route.ts`.
//!
//! The front handlers return the `deferred` `pluralKitSync` meta
//! immediately (see `front_http::deferred_meta`) and this module runs the
//! provider update in a fire-and-forget task: local front writes never
//! depend on PluralKit, and every failure is only logged. All provider
//! traffic goes through the existing [`PluralKitClient`] seam from
//! `member_sync_http`; token and link reads use the owner-scoped store
//! helpers from `solara_store::member_sync`.

use crate::member_sync_http::{
    PLURALKIT_REQUEST_TIMEOUT_MS, PLURALKIT_TIMEOUT_MESSAGE, PluralKitClient, PluralKitError,
    ReqwestPluralKitClient,
};
use serde_json::{Value, json};
use solara_store::member_sync::{self, IntegrationTokenSecrets};
use sqlx::PgPool;
use std::collections::HashMap;
use std::time::Duration;

/// Mirror `normalizeMemberIds`: trim each id, drop blanks, dedupe keeping
/// first occurrence order.
pub(crate) fn normalize_member_ids(member_ids: &[String]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for value in member_ids {
        let trimmed = solara_domain::trim_js(value);
        if !trimmed.is_empty() && !seen.iter().any(|id| id == trimmed) {
            seen.push(trimmed.to_owned());
        }
    }
    seen
}

/// Local members resolved to PluralKit external ids, mirroring the TS
/// route's `resolvePluralKitExternalIds` plus `normalizeResolverPayload`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedFront {
    pub external_member_ids: Vec<String>,
    pub unresolved_local_member_ids: Vec<String>,
}

/// Build the resolved mapping from stored `(member_id, external_id)` rows,
/// in local-member order. Rows with an empty member or external id are
/// skipped (TS route), later rows win on duplicate members (TS `Map.set`),
/// and the external list is normalized like the TS resolver payload.
fn resolve_from_links(local_member_ids: &[String], links: &[(String, String)]) -> ResolvedFront {
    let local = normalize_member_ids(local_member_ids);
    let mut by_member: HashMap<&str, &str> = HashMap::new();
    for (member_id, external_id) in links {
        if member_id.is_empty() || external_id.is_empty() {
            continue;
        }
        by_member.insert(member_id.as_str(), external_id.as_str());
    }
    let mut external_raw: Vec<String> = Vec::new();
    let mut unresolved_local_member_ids: Vec<String> = Vec::new();
    for member_id in &local {
        match by_member.get(member_id.as_str()) {
            Some(external_id) => external_raw.push((*external_id).to_owned()),
            None => unresolved_local_member_ids.push(member_id.clone()),
        }
    }
    ResolvedFront {
        external_member_ids: normalize_member_ids(&external_raw),
        unresolved_local_member_ids,
    }
}

/// Mirror the TS route resolver: no links query for an empty front
/// (switch-out), else one owner-scoped `member_external_links` read.
async fn resolve_external_ids(
    pool: &PgPool,
    system_id: &str,
    local_member_ids: &[String],
) -> Result<ResolvedFront, sqlx::Error> {
    if local_member_ids.is_empty() {
        return Ok(ResolvedFront {
            external_member_ids: Vec::new(),
            unresolved_local_member_ids: Vec::new(),
        });
    }
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT member_id, external_id FROM member_external_links
         WHERE system_id = $1 AND provider = $2 AND member_id = ANY($3)",
    )
    .bind(system_id)
    .bind(member_sync::PROVIDER_PLURALKIT)
    .bind(local_member_ids)
    .fetch_all(pool)
    .await?;
    Ok(resolve_from_links(local_member_ids, &rows))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SyncStatus {
    Synced,
    Skipped,
    Failed,
}

impl SyncStatus {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Synced => "synced",
            Self::Skipped => "skipped",
            Self::Failed => "failed",
        }
    }
}

/// Internal outcome mirroring the TS `syncFrontToPluralKit` return value.
/// Only logged (the wire meta stays `deferred`); the success `http_status`
/// is `None` because the [`PluralKitClient`] seam returns the parsed body
/// without the HTTP status the TS `fetch` response carries.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FrontSyncOutcome {
    pub status: SyncStatus,
    pub reason_code: String,
    pub provider_status: &'static str,
    pub http_status: Option<u16>,
    pub mapped_count: usize,
    pub unmapped_ids: Vec<String>,
    pub details: Value,
}

fn request_id_for_log(request_id: Option<&str>) -> &str {
    match request_id {
        Some(value) => {
            let trimmed = solara_domain::trim_js(value);
            if trimmed.is_empty() { "null" } else { trimmed }
        }
        None => "null",
    }
}

/// Mirror `syncFrontToPluralKit` with the token and external-id resolution
/// already performed by the caller (the TS injected deps). A non-timeout
/// transport failure propagates as `Err`, like the TS rethrow that the
/// deferred wrapper catches as an unexpected error.
pub(crate) async fn sync_front_with<C: PluralKitClient>(
    client: &C,
    token: Option<&str>,
    local_member_ids: &[String],
    resolved: Option<&ResolvedFront>,
    system_id: &str,
    request_id: Option<&str>,
) -> Result<FrontSyncOutcome, PluralKitError> {
    let local = normalize_member_ids(local_member_ids);
    let request_id = request_id_for_log(request_id);

    let token = token.filter(|value| !value.is_empty());
    let Some(token) = token else {
        eprintln!(
            "[front-sync] pluralKit sync skipped: missing token event=pluralkit_front_sync_skipped reasonCode=missing_saved_token requestId={request_id} systemId={system_id}"
        );
        return Ok(FrontSyncOutcome {
            status: SyncStatus::Skipped,
            reason_code: "missing_saved_token".to_owned(),
            provider_status: "skipped",
            http_status: None,
            mapped_count: 0,
            unmapped_ids: local,
            details: Value::Null,
        });
    };

    let Some(resolved) = resolved else {
        eprintln!(
            "[front-sync] pluralKit sync failed: invalid resolver payload event=pluralkit_front_sync_failed reasonCode=internal_mapping_error requestId={request_id} systemId={system_id}"
        );
        return Ok(FrontSyncOutcome {
            status: SyncStatus::Failed,
            reason_code: "internal_mapping_error".to_owned(),
            provider_status: "error",
            http_status: None,
            mapped_count: 0,
            unmapped_ids: local,
            details: Value::Null,
        });
    };

    if resolved.external_member_ids.is_empty() && !local.is_empty() {
        eprintln!(
            "[front-sync] pluralKit sync skipped: no mapped external members event=pluralkit_front_sync_skipped reasonCode=no_mapped_members requestId={request_id} systemId={system_id} localMemberCount={}",
            local.len()
        );
        return Ok(FrontSyncOutcome {
            status: SyncStatus::Skipped,
            reason_code: "no_mapped_members".to_owned(),
            provider_status: "skipped",
            http_status: None,
            mapped_count: 0,
            unmapped_ids: resolved.unresolved_local_member_ids.clone(),
            details: json!({"localMemberCount": local.len()}),
        });
    }

    if !resolved.unresolved_local_member_ids.is_empty() {
        eprintln!(
            "[front-sync] pluralKit sync proceeding with partial member mapping event=pluralkit_front_sync_partial_mapping reasonCode=partial_member_links requestId={request_id} systemId={system_id} mappedCount={} unmappedCount={}",
            resolved.external_member_ids.len(),
            resolved.unresolved_local_member_ids.len()
        );
    }

    let result = client
        .send_json(
            token.to_owned(),
            "POST",
            "/systems/@me/switches".to_owned(),
            json!({"members": resolved.external_member_ids}),
        )
        .await;

    match result {
        Ok(_) => {
            let reason_code = if local.is_empty() {
                "switch_out_created"
            } else if resolved.unresolved_local_member_ids.is_empty() {
                "switch_created"
            } else {
                "partial_member_links"
            };
            eprintln!(
                "[front-sync] pluralKit sync completed event=pluralkit_front_sync_synced reasonCode={reason_code} requestId={request_id} systemId={system_id} mappedCount={} unmappedCount={} switchOut={}",
                resolved.external_member_ids.len(),
                resolved.unresolved_local_member_ids.len(),
                local.is_empty()
            );
            Ok(FrontSyncOutcome {
                status: SyncStatus::Synced,
                reason_code: reason_code.to_owned(),
                provider_status: "ok",
                http_status: None,
                mapped_count: resolved.external_member_ids.len(),
                unmapped_ids: resolved.unresolved_local_member_ids.clone(),
                details: json!({"membersPushed": resolved.external_member_ids.len()}),
            })
        }
        Err(PluralKitError::Transport) => Err(PluralKitError::Transport),
        Err(PluralKitError::Remote(remote)) => {
            let mapped_count = resolved.external_member_ids.len();
            let unmapped_ids = resolved.unresolved_local_member_ids.clone();
            if remote.status == 504 && remote.message == PLURALKIT_TIMEOUT_MESSAGE {
                eprintln!(
                    "[front-sync] pluralKit sync timed out event=pluralkit_front_sync_failed reasonCode=provider_timeout requestId={request_id} systemId={system_id} timeoutMs={PLURALKIT_REQUEST_TIMEOUT_MS}"
                );
                return Ok(FrontSyncOutcome {
                    status: SyncStatus::Failed,
                    reason_code: "provider_timeout".to_owned(),
                    provider_status: "error",
                    http_status: None,
                    mapped_count,
                    unmapped_ids,
                    details: json!({"timeoutMs": PLURALKIT_REQUEST_TIMEOUT_MS}),
                });
            }
            // PluralKit returns HTTP 400 when the requested switch is
            // already current; idempotent success, not a sync error.
            if remote.status == 400
                && remote
                    .message
                    .to_lowercase()
                    .contains("member list identical to current fronter list")
            {
                eprintln!(
                    "[front-sync] pluralKit already matches local front event=pluralkit_front_sync_synced reasonCode=already_in_sync requestId={request_id} systemId={system_id} mappedCount={mapped_count}"
                );
                return Ok(FrontSyncOutcome {
                    status: SyncStatus::Synced,
                    reason_code: "already_in_sync".to_owned(),
                    provider_status: "ok",
                    http_status: Some(remote.status),
                    mapped_count,
                    unmapped_ids,
                    details: json!({"message": remote.message}),
                });
            }
            let reason_code = if remote.status == 429 {
                "rate_limited"
            } else {
                "provider_rejected_switch"
            };
            eprintln!(
                "[front-sync] pluralKit sync failed event=pluralkit_front_sync_failed reasonCode={reason_code} requestId={request_id} systemId={system_id} statusCode={} message={}",
                remote.status, remote.message
            );
            Ok(FrontSyncOutcome {
                status: SyncStatus::Failed,
                reason_code: reason_code.to_owned(),
                provider_status: "error",
                http_status: Some(remote.status),
                mapped_count,
                unmapped_ids,
                // TS carries retryAfter for 429s from the raw body; the
                // client seam has already folded it into `message`.
                details: json!({
                    "statusCode": remote.status,
                    "message": remote.message,
                    "retryAfter": Value::Null,
                }),
            })
        }
    }
}

/// Mirror the deferred wrapper body: one bounded retry after 750 ms on
/// `provider_timeout`, then log-and-drop. Transport errors propagate so
/// the caller logs them as unexpected, like the TS `.catch`.
pub(crate) async fn run_deferred_sync_with<C: PluralKitClient>(
    client: &C,
    token: Option<&str>,
    resolved: Option<&ResolvedFront>,
    local_member_ids: &[String],
    system_id: &str,
    request_id: &str,
) -> Result<FrontSyncOutcome, PluralKitError> {
    let mut outcome = sync_front_with(
        client,
        token,
        local_member_ids,
        resolved,
        system_id,
        Some(request_id),
    )
    .await?;

    if outcome.status == SyncStatus::Failed && outcome.reason_code == "provider_timeout" {
        tokio::time::sleep(Duration::from_millis(750)).await;
        eprintln!(
            "[front-sync] retrying pluralKit after timeout event=pluralkit_front_sync_retry requestId={request_id} systemId={system_id}"
        );
        outcome = sync_front_with(
            client,
            token,
            local_member_ids,
            resolved,
            system_id,
            Some(request_id),
        )
        .await?;
    }

    if outcome.status == SyncStatus::Failed {
        eprintln!(
            "[front-sync] deferred pluralKit sync failed event=pluralkit_front_sync_deferred_failed requestId={request_id} systemId={system_id} reasonCode={} httpStatus={:?} providerStatus={} mappedCount={} unmappedCount={} details={}",
            outcome.reason_code,
            outcome.http_status,
            outcome.provider_status,
            outcome.mapped_count,
            outcome.unmapped_ids.len(),
            outcome.details
        );
    } else {
        eprintln!(
            "[front-sync] deferred pluralKit sync completed event=pluralkit_front_sync_deferred_completed requestId={request_id} systemId={system_id} status={} providerStatus={} reasonCode={} mappedCount={} unmappedCount={} details={}",
            outcome.status.as_str(),
            outcome.provider_status,
            outcome.reason_code,
            outcome.mapped_count,
            outcome.unmapped_ids.len(),
            outcome.details
        );
    }
    Ok(outcome)
}

/// Production background body: read the persisted token first (no token,
/// no resolve query and no provider call, exactly like TS), resolve the
/// external ids, then run the deferred sync. Every failure is logged and
/// swallowed; this never fails the already-committed front request.
async fn run_deferred(
    pool: PgPool,
    system_id: String,
    member_ids: Vec<String>,
    request_id: String,
) {
    let local = normalize_member_ids(&member_ids);
    let secrets = IntegrationTokenSecrets::from_env();
    let token = match member_sync::read_persisted_token(
        &pool,
        &secrets,
        &system_id,
        member_sync::PROVIDER_PLURALKIT,
    )
    .await
    {
        Ok(token) => token.filter(|value| !value.is_empty()),
        Err(error) => {
            eprintln!(
                "[front-sync] deferred pluralKit sync crashed unexpectedly event=pluralkit_front_sync_deferred_unexpected_error requestId={request_id} systemId={system_id} error={error}"
            );
            return;
        }
    };

    let Some(token) = token else {
        // The same two log lines TS emits inside the sync (skipped) and
        // the deferred wrapper (completed) for a missing token.
        eprintln!(
            "[front-sync] pluralKit sync skipped: missing token event=pluralkit_front_sync_skipped reasonCode=missing_saved_token requestId={request_id} systemId={system_id}"
        );
        eprintln!(
            "[front-sync] deferred pluralKit sync completed event=pluralkit_front_sync_deferred_completed requestId={request_id} systemId={system_id} status=skipped providerStatus=skipped reasonCode=missing_saved_token mappedCount=0 unmappedCount={} details=null",
            local.len()
        );
        return;
    };

    let resolved = match resolve_external_ids(&pool, &system_id, &local).await {
        Ok(resolved) => resolved,
        Err(error) => {
            eprintln!(
                "[front-sync] deferred pluralKit sync crashed unexpectedly event=pluralkit_front_sync_deferred_unexpected_error requestId={request_id} systemId={system_id} error={error}"
            );
            return;
        }
    };

    let client = match ReqwestPluralKitClient::new() {
        Ok(client) => client,
        Err(error) => {
            eprintln!(
                "[front-sync] deferred pluralKit sync crashed unexpectedly event=pluralkit_front_sync_deferred_unexpected_error requestId={request_id} systemId={system_id} error={error:?}"
            );
            return;
        }
    };

    if let Err(error) = run_deferred_sync_with(
        &client,
        Some(&token),
        Some(&resolved),
        &local,
        &system_id,
        &request_id,
    )
    .await
    {
        eprintln!(
            "[front-sync] deferred pluralKit sync crashed unexpectedly event=pluralkit_front_sync_deferred_unexpected_error requestId={request_id} systemId={system_id} error={error:?}"
        );
    }
}

/// Fire-and-forget scheduling, mirroring TS `waitUntil(...)`: spawn the
/// deferred sync and return immediately. The caller has already committed
/// the local front write and built the `deferred` response meta.
pub(crate) fn schedule_deferred_front_sync(
    pool: PgPool,
    system_id: String,
    member_ids: Vec<String>,
    request_id: String,
) {
    tokio::spawn(async move {
        run_deferred(pool, system_id, member_ids, request_id).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::member_sync_http::RemoteSyncError;
    use std::collections::VecDeque;
    use std::future::Future;
    use std::sync::Mutex;

    #[derive(Debug, Clone, PartialEq)]
    struct RecordedCall {
        token: String,
        method: &'static str,
        path: String,
        body: Value,
    }

    /// Recording stub for the [`PluralKitClient`] seam: queued responses in
    /// order, defaulting to a created switch. No network, no database.
    struct StubClient {
        calls: Mutex<Vec<RecordedCall>>,
        responses: Mutex<VecDeque<Result<Value, PluralKitError>>>,
    }

    impl StubClient {
        fn new(responses: Vec<Result<Value, PluralKitError>>) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                responses: Mutex::new(responses.into_iter().collect()),
            }
        }

        fn recorded(&self) -> Vec<RecordedCall> {
            self.calls.lock().expect("stub lock").clone()
        }
    }

    #[allow(clippy::manual_async_fn)]
    impl PluralKitClient for StubClient {
        fn get_json<'a>(
            &'a self,
            _token: String,
            _path: String,
        ) -> impl Future<Output = Result<Value, PluralKitError>> + Send + 'a {
            // Front sync never reads; surface misuse as a transport error.
            async move { Err(PluralKitError::Transport) }
        }

        fn send_json<'a>(
            &'a self,
            token: String,
            method: &'static str,
            path: String,
            body: Value,
        ) -> impl Future<Output = Result<Value, PluralKitError>> + Send + 'a {
            async move {
                self.calls.lock().expect("stub lock").push(RecordedCall {
                    token,
                    method,
                    path,
                    body,
                });
                self.responses
                    .lock()
                    .expect("stub lock")
                    .pop_front()
                    .unwrap_or_else(|| Ok(json!({"id": "switch-1"})))
            }
        }
    }

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn resolved(external: &[&str], unresolved: &[&str]) -> ResolvedFront {
        ResolvedFront {
            external_member_ids: ids(external),
            unresolved_local_member_ids: ids(unresolved),
        }
    }

    fn timeout_error() -> Result<Value, PluralKitError> {
        Err(PluralKitError::Remote(RemoteSyncError {
            status: 504,
            message: PLURALKIT_TIMEOUT_MESSAGE.to_owned(),
        }))
    }

    #[tokio::test]
    async fn pk_sync_skips_without_token_and_never_calls_remote() {
        let client = StubClient::new(vec![]);
        let outcome = sync_front_with(
            &client,
            None,
            &ids(&["member-a"]),
            Some(&resolved(&["pk-member-a"], &[])),
            "system-1",
            Some("req-1"),
        )
        .await
        .expect("skip is an outcome, not an error");
        assert_eq!(outcome.status, SyncStatus::Skipped);
        assert_eq!(outcome.reason_code, "missing_saved_token");
        assert_eq!(outcome.provider_status, "skipped");
        assert_eq!(outcome.mapped_count, 0);
        assert_eq!(outcome.unmapped_ids, ["member-a"]);
        assert!(client.recorded().is_empty());
    }

    #[tokio::test]
    async fn pk_sync_start_pushes_switch_with_mapped_members() {
        let client = StubClient::new(vec![]);
        let outcome = sync_front_with(
            &client,
            Some("pk-token"),
            &ids(&["member-a", "member-b"]),
            Some(&resolved(&["pk-member-a", "pk-member-b"], &[])),
            "system-1",
            Some("req-1"),
        )
        .await
        .expect("sync succeeds");
        assert_eq!(outcome.status, SyncStatus::Synced);
        assert_eq!(outcome.reason_code, "switch_created");
        assert_eq!(outcome.provider_status, "ok");
        assert_eq!(outcome.mapped_count, 2);
        assert!(outcome.unmapped_ids.is_empty());
        let calls = client.recorded();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].token, "pk-token");
        assert_eq!(calls[0].method, "POST");
        assert_eq!(calls[0].path, "/systems/@me/switches");
        assert_eq!(
            calls[0].body,
            json!({"members": ["pk-member-a", "pk-member-b"]})
        );
    }

    #[tokio::test]
    async fn pk_sync_end_pushes_empty_switch_out() {
        let client = StubClient::new(vec![]);
        let outcome = sync_front_with(
            &client,
            Some("pk-token"),
            &ids(&[]),
            Some(&resolved(&[], &[])),
            "system-1",
            Some("req-1"),
        )
        .await
        .expect("sync succeeds");
        assert_eq!(outcome.status, SyncStatus::Synced);
        assert_eq!(outcome.reason_code, "switch_out_created");
        let calls = client.recorded();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].body, json!({"members": []}));
    }

    #[tokio::test]
    async fn pk_sync_partial_mapping_still_pushes_mapped_members() {
        let client = StubClient::new(vec![]);
        let outcome = sync_front_with(
            &client,
            Some("pk-token"),
            &ids(&["member-a", "member-b"]),
            Some(&resolved(&["pk-member-a"], &["member-b"])),
            "system-1",
            Some("req-1"),
        )
        .await
        .expect("sync succeeds");
        assert_eq!(outcome.status, SyncStatus::Synced);
        assert_eq!(outcome.reason_code, "partial_member_links");
        assert_eq!(outcome.mapped_count, 1);
        assert_eq!(outcome.unmapped_ids, ["member-b"]);
        assert_eq!(client.recorded().len(), 1);
    }

    #[tokio::test]
    async fn pk_sync_without_any_mapped_member_skips_without_remote_call() {
        let client = StubClient::new(vec![]);
        let outcome = sync_front_with(
            &client,
            Some("pk-token"),
            &ids(&["member-a"]),
            Some(&resolved(&[], &["member-a"])),
            "system-1",
            Some("req-1"),
        )
        .await
        .expect("skip is an outcome, not an error");
        assert_eq!(outcome.status, SyncStatus::Skipped);
        assert_eq!(outcome.reason_code, "no_mapped_members");
        assert_eq!(outcome.details, json!({"localMemberCount": 1}));
        assert!(client.recorded().is_empty());
    }

    #[tokio::test]
    async fn pk_sync_identical_remote_switch_counts_as_synced() {
        let client = StubClient::new(vec![Err(PluralKitError::Remote(RemoteSyncError {
            status: 400,
            message: "Member list identical to current fronter list.".to_owned(),
        }))]);
        let outcome = sync_front_with(
            &client,
            Some("pk-token"),
            &ids(&["member-a"]),
            Some(&resolved(&["pk-member-a"], &[])),
            "system-1",
            Some("req-1"),
        )
        .await
        .expect("identical switch is an outcome, not an error");
        assert_eq!(outcome.status, SyncStatus::Synced);
        assert_eq!(outcome.reason_code, "already_in_sync");
        assert_eq!(outcome.provider_status, "ok");
        assert_eq!(outcome.http_status, Some(400));
        assert_eq!(client.recorded().len(), 1);
    }

    #[tokio::test]
    async fn pk_sync_provider_rejection_fails_with_http_status() {
        let client = StubClient::new(vec![Err(PluralKitError::Remote(RemoteSyncError {
            status: 401,
            message: "unauthorized token".to_owned(),
        }))]);
        let outcome = sync_front_with(
            &client,
            Some("pk-token"),
            &ids(&[]),
            Some(&resolved(&[], &[])),
            "system-1",
            Some("req-1"),
        )
        .await
        .expect("rejection is an outcome, not an error");
        assert_eq!(outcome.status, SyncStatus::Failed);
        assert_eq!(outcome.reason_code, "provider_rejected_switch");
        assert_eq!(outcome.http_status, Some(401));
        assert_eq!(
            outcome.details,
            json!({
                "statusCode": 401,
                "message": "unauthorized token",
                "retryAfter": Value::Null,
            })
        );
    }

    #[tokio::test]
    async fn pk_sync_maps_client_timeout_to_provider_timeout() {
        let client = StubClient::new(vec![timeout_error()]);
        let outcome = sync_front_with(
            &client,
            Some("pk-token"),
            &ids(&["member-a"]),
            Some(&resolved(&["pk-member-a"], &[])),
            "system-1",
            Some("req-1"),
        )
        .await
        .expect("timeout is an outcome, not an error");
        assert_eq!(outcome.status, SyncStatus::Failed);
        assert_eq!(outcome.reason_code, "provider_timeout");
        assert_eq!(outcome.http_status, None);
        assert_eq!(
            outcome.details,
            json!({"timeoutMs": PLURALKIT_REQUEST_TIMEOUT_MS})
        );
    }

    #[tokio::test]
    async fn pk_deferred_retries_once_on_timeout_then_succeeds() {
        let client = StubClient::new(vec![timeout_error(), Ok(json!({"id": "switch-1"}))]);
        let outcome = run_deferred_sync_with(
            &client,
            Some("pk-token"),
            Some(&resolved(&["pk-member-a"], &[])),
            &ids(&["member-a"]),
            "system-1",
            "req-1",
        )
        .await
        .expect("retry succeeds");
        assert_eq!(outcome.status, SyncStatus::Synced);
        assert_eq!(outcome.reason_code, "switch_created");
        assert_eq!(client.recorded().len(), 2);
    }

    #[tokio::test]
    async fn pk_deferred_does_not_retry_rate_limit() {
        let client = StubClient::new(vec![Err(PluralKitError::Remote(RemoteSyncError {
            status: 429,
            message: "PluralKit rate limited. Please try again.".to_owned(),
        }))]);
        let outcome = run_deferred_sync_with(
            &client,
            Some("pk-token"),
            Some(&resolved(&["pk-member-a"], &[])),
            &ids(&["member-a"]),
            "system-1",
            "req-1",
        )
        .await
        .expect("rate limit is an outcome, not an error");
        assert_eq!(outcome.status, SyncStatus::Failed);
        assert_eq!(outcome.reason_code, "rate_limited");
        assert_eq!(outcome.http_status, Some(429));
        assert_eq!(client.recorded().len(), 1);
    }

    #[test]
    fn pk_normalize_and_resolve_links_in_local_order() {
        assert_eq!(
            normalize_member_ids(&ids(&[" a ", "", "b", "a", "   ", "b"])),
            ["a", "b"]
        );
        let resolved_front = resolve_from_links(
            &ids(&["member-b", "member-a", "member-c"]),
            &[
                ("member-a".to_owned(), "pk-a".to_owned()),
                ("member-b".to_owned(), "".to_owned()),
                ("member-x".to_owned(), "pk-x".to_owned()),
            ],
        );
        assert_eq!(resolved_front.external_member_ids, ["pk-a"]);
        assert_eq!(
            resolved_front.unresolved_local_member_ids,
            ["member-b", "member-c"]
        );
    }
}
