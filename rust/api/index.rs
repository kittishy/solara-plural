//! Vercel Rust Function entry (catch-all, see `../vercel.json`).
//!
//! Same integration shape as the proven hosting-spike harness
//! (`vercel_runtime` 2.4 + `VercelLayer` under `vercel_runtime::run`):
//! the full `solara-server` router is served as one Function, with a
//! lazy sqlx pool (max 1 connection per instance, opened on first query)
//! instead of the local binary's eager pool. `/health` answers without
//! any DB env, exactly like the local binary.
//!
//! Hosted-mode caveats (docs/rust/HOSTING_SPIKE.md §5.3): the pool size
//! is 1 per warm instance against Supabase's pooler; set
//! `SOLARA_PG_STATEMENT_CACHE=off` when the URL uses Supavisor
//! transaction mode (6543), which rejects prepared statements; the
//! 16 MiB import route still exceeds the 4.5 MB Function request limit.

use solara_server::serverless_app_from_env;
use tower::ServiceBuilder;
use vercel_runtime::{Error, axum::VercelLayer};

#[tokio::main]
async fn main() -> Result<(), Error> {
    let router = serverless_app_from_env();
    let app = ServiceBuilder::new()
        .layer(VercelLayer::new())
        .service(router);
    vercel_runtime::run(app).await
}
