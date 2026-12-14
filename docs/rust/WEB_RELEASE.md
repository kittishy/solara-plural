# Rust web and PWA release • 2026-12-14

Candidate based on 93e742d. No production switch recorded here. On main, rust/vercel.json contains the production schedule. Earlier unscheduled builds refer to solara/rust-web. The old missing-entry notes in CUTOVER.md predate rust/api/index.rs. Use CUTOVER.md for the environment inventory, rehearsal and rollback criteria. Android native development is separate.

## Evidence and limits

- Production Digital Asset Links returned HTTP 200 and the same package and SHA-256 as the locally signed TWA. The test pins this public certificate. Device launch after migration still requires validation.
- Read-only production catalog inspection found systems.id (text) and no system_id columns for the three Rust tables. No production DDL was applied. Do not use the disposable QA2 database as production.
- 34 script tests passed locally. The Windows build stopped at the C dependency ring. Require the GitHub Linux run for the candidate, including the disposable PostgreSQL suite. Earlier QA2 results in HANDOFF.md do not cover this revision.

## Release procedure

1. Use rust/ as working directory. Preserve the current production deployment and rehearse restoration of a verified backup before writing to production. Validate the candidate with a disposable database first. Avoid logging secrets, account data and connection strings.
2. With the intended database connection already configured in the PostgreSQL client, run `psql -X -f scripts/install-private-schema.sql`. This wraps sessions, SSE, import chunks and access checks in one transaction. Run `psql -X -v ON_ERROR_STOP=1 -f scripts/check-private-schema.sql` as the runtime role. If RLS filters that role, review ownership and permissions without disabling RLS.
3. Verify the isolated Vercel project uses the Rust root, production secret inventory, SOLARA_RUST_DATABASE_URL and the correct pool mode. Test authentication, member privacy, front and notes persistence, import, SMTP, Web Push and PluralKit with synthetic accounts. A green /health alone proves no database access.
4. Run `node scripts/web-release.mjs https://CANDIDATE_HOST` on the public candidate. It rejects redirects on association, a missing certificate, a changed PWA identity and a stale worker. Test upgrade from v12 online, then offline retry and reconnect. Verify a new login is possible.
5. At cutover only, stop the previous schedule, deploy with the scheduled rust/vercel.json from main and preserve the exact public alias. Confirm one 06:00 UTC maintenance job with CRON_SECRET. Check expiredImports, expiredSseTokens and expiredSessions individually because partial failures can return HTTP 200.
6. Repeat `node scripts/web-release.mjs https://solara-plural.vercel.app`, sign in on the installed TWA and PWA, and inspect runtime errors. If association, persistence, privacy or login fails, restore the previous deployment and its single schedule. Leave the additive tables in place. Users must reauthenticate on rollback.

## Hosted check of 42f8dc6

GitHub Actions run 49319924786 passed both jobs, including the disposable restore, 281 Rust tests and the container HTTP check. Vercel QA2 preview dpl_8Xet5dRNdQQYgvoLwoPxUEPMfMWm built this revision. The health route returned 200 while /pt-BR/login, /manifest.json, /service-worker.js and /.well-known/assetlinks.json returned 404. This matches the serverless fallback for an absent or unparseable database URL. Do not promote. Reprovision isolated QA data and check preview-scoped configuration before repeating the hosted check. The rehearsal now also probes the running restored server using the public TWA association. HTTP is allowed only on IPv4 loopback.

## Main branch deployment contract

D053 supersedes the separate-project plan for the final alias. Use the same Vercel project with root rust/, framework Other and one active cron. Use an isolated database for preview validation. An explicit Rust connection must use a session-capable endpoint. The fallback reads SUPABASE_DATABASE_URL exclusively when VERCEL_ENV equals production and rewrites only the Supavisor pooler port from 6543 to 5432. This does not modify the old deployment or its credentials.

Check /ready in addition to /health. Readiness probes the private-table access checks under the runtime role and fails closed after five seconds. It never returns SQL diagnostics or user data. Run the web probe and a synthetic authenticated round trip before promotion. Never use production secrets in GitHub Actions. If the database configuration is missing, static PWA assets can still load but application pages and readiness are unavailable.

The deployment of 9a8af63 remains the rollback target until a new production release is recorded. Reverting requires restoring that deployment and its single schedule, and returning the project root and framework to their previous values before the next legacy build. Retain the private tables on rollback.

## Main release check • 2026-12-14

[Candidate 2757bb9](https://github.com/kittishy/solara-plural/commit/2757bb98687daacd3b64a03f195d5ebdabb54a8d) passed [both GitHub Actions jobs](https://github.com/kittishy/solara-plural/actions/runs/49326287011), including the restored database smoke, 283 Rust tests, 37 script tests and container HTTP verification. The main branch uses rust/ as the Vercel root. It contains no Next.js web application.

Vercel preview dpl_5jggFQErsvnMM8GBu7GaZZrZqq6j built successfully. /health, /manifest.json and /service-worker.js returned 200. The worker contains solara-rust-v13. /ready and /pt-BR/login returned 503, and /.well-known/assetlinks.json returned an empty array. This preview is not eligible for promotion. The public certificate must also match on the candidate.

The production checkpoint attempt was blocked and no checkpoint schema was created. The preview is isolated from the production database by design. Do not treat the synthetic restore as a production backup. Verify a native production dump and restore, install the private schema, then repeat readiness, association and authenticated checks on a staged build. The existing production deployment dpl_7ek2ARsRxM8bHvK2EYpGpxq44Fbh remains on master. No alias was switched.
