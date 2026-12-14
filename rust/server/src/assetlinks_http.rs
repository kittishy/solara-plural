use axum::{
    Router,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;

pub fn routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route("/api/well-known/assetlinks", get(assetlinks))
        // The Digital Asset Links spec path, served by the Next.js
        // rewrite in next.config.mjs (`/.well-known/assetlinks.json` ->
        // `/api/well-known/assetlinks`); registered here so the Rust
        // origin answers the verifier directly.
        .route("/.well-known/assetlinks.json", get(assetlinks))
}

#[derive(Serialize)]
struct Statement {
    relation: Vec<String>,
    target: Target,
}

#[derive(Serialize)]
struct Target {
    namespace: String,
    package_name: String,
    sha256_cert_fingerprints: Vec<String>,
}

fn env_trimmed(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// GET /api/well-known/assetlinks mirrors
/// `app/api/well-known/assetlinks/route.ts` exactly: the Digital Asset
/// Links statements are built from `TWA_PACKAGE_NAME` and the
/// comma-separated `TWA_SHA256_FINGERPRINTS` env vars (trimmed,
/// uppercased, empties dropped). When either is unset the body is the
/// valid empty manifest `[]`. Either way the response is JSON with
/// `Cache-Control: public, max-age=3600`. No database is involved.
async fn assetlinks() -> Response {
    let body = match (
        env_trimmed("TWA_PACKAGE_NAME"),
        env_trimmed("TWA_SHA256_FINGERPRINTS"),
    ) {
        (Some(package_name), Some(fingerprints_raw)) => {
            let fingerprints = fingerprints_raw
                .split(',')
                .map(|value| value.trim().to_uppercase())
                .filter(|value| !value.is_empty())
                .collect();
            let statements = vec![Statement {
                relation: vec!["delegate_permission/common.handle_all_urls".to_owned()],
                target: Target {
                    namespace: "android_app".to_owned(),
                    package_name,
                    sha256_cert_fingerprints: fingerprints,
                },
            }];
            serde_json::to_string(&statements).unwrap_or_else(|_| "[]".to_owned())
        }
        _ => "[]".to_owned(),
    };

    let mut headers = HeaderMap::new();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600"),
    );
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    (StatusCode::OK, headers, body).into_response()
}
