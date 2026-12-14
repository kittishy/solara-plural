# Solara Plural

Rust web application for plural systems. The site and installable PWA share one Axum server, Leptos SSR pages, PostgreSQL and an Android Trusted Web Activity origin. Native Android work is independent.

## Develop

Run these commands from rust/ with the pinned Rust toolchain. Use a disposable PostgreSQL database initialized from scripts/test-schema.mjs for development. Supply its connection via SOLARA_RUST_DATABASE_URL. Keep credentials out of source control.

    cargo fmt --all -- --check
    cargo clippy --locked --workspace --all-targets -- -D warnings
    cargo test --locked --workspace
    cargo run --locked -p solara-server --bin solara-server

The local address is http://127.0.0.1:39180. Without a configured database the public assets and /health remain available. /ready must return 200 before accepting traffic. The CI workflow exercises a disposable restore, a real sign-in, the web release probe and PostgreSQL integration tests.

## Release

Set the Vercel project root to rust/ and framework to Other. The entry point is api/index.rs. Keep the public origin https://solara-plural.vercel.app. Only one deployment may run the daily maintenance schedule.

Read [the release record](docs/rust/WEB_RELEASE.md) and [D053](docs/DECISIONS.md) first. The earlier architecture documents describe the migration baseline. Production runs the Rust workspace on the existing Supabase database. The legacy Next.js application is retrievable from Git history at 9a8af63. The SQL migration journal remains necessary for existing accounts. Do not apply the test bootstrap to production.
