# UPDATE_PLAN.md — Solara Plural Quality & Polish Plan

> **Status:** proposal only. Nothing in this file is approved for implementation.
> **Base:** `master` @ `022bbe6` — *"Polish daily web flows and add private previews and a pinned note (#32)"*
> **Date:** 2026-12-07
>
> Before acting on any item, read `docs/AGENT_HARNESS.md` §7 (idea-fit rubric) and §8 (validation matrix), plus the item's source doc.

---

## 1. How this plan was built

Inspected: `AGENTS.md`, `docs/MASTER_CONTEXT.md`, `docs/PROJECT_STYLE_GUIDE.md`, `docs/ARCHITECTURE.md`, `docs/DATA_MODEL.md`, `docs/DECISIONS.md`, `docs/ROADMAP.md`, `docs/KNOWN_ISSUES.md`, `docs/IDEAS.md`, `docs/UX_DECISIONS.md`, `docs/UX_NOTES.md`, `docs/CHANGELOG.md`, `package.json`, `drizzle/`, `lib/front.ts`, `lib/db/schema.ts`, `app/**`, `mobile-app/docs/MOBILE_BACKEND_TODO.md`.

Filtering rules applied:

1. **Rubric score** = six categories × 0–2 (max 12), from `AGENT_HARNESS.md` §7.
2. **No re-proposals.** Anything already shipped is out (import/export, tags, retroactive front editing, `prefers-reduced-motion` are done).
3. **Immutable rules respected.** Nothing here creates hierarchy between members, adds new features to a "Mudança" session, or redesigns working components (`UX_DECISIONS.md` §"Regras que nao mudam").
4. **Removed features stay removed.** No chat, no partner feature.
5. **Smallest durable change.** Reversible work first; production mutation needs explicit instruction.

---

## 2. Summary

| # | Item | Priority | Rubric | Effort | Type |
|---|---|---|---|---|---|
| 0.1 | Repair the Drizzle migration journal (`ISSUE-013`) | P0 | 11/12 | S | Reliability blocker |
| 0.2 | Android auth contract (`ISSUE-015`) | P0 | 9/12 | M | Reliability |
| 0.3 | Avatars → private object storage (`ISSUE-017`) | P0 | 8/12 | L | Reliability / data |
| 1.1 | Mudança 1 — simplified home | P1 | 11/12 | S | UX (already decided) |
| 1.2 | Mudança 2 — verify front switch from member list | P1 | 11/12 | XS | UX (verify only) |
| 2.1 | Privacy labels for private content | P2 | 11/12 | S | Fine-tuning |
| 2.2 | 14px typography floor | P2 | 9/12 | S | Fine-tuning |
| 2.3 | 44×44 touch targets | P2 | 9/12 | S | Fine-tuning |
| 2.4 | Empty / loading / error states | P2 | 9/12 | M | Fine-tuning |
| 2.5 | Dashboard density pass | P2 | 8/12 | S | Fine-tuning |
| 2.6 | Archive / unarchive UI | P2 | 8/12 | M | Small feature |
| 3.1 | Passkeys | P3 | 8/12 | L | Small feature |
| 3.2 | TOTP 2FA | P3 | 7/12 | M | Small feature |

Effort scale: **XS** = under an hour, **S** = half a day, **M** = 1–3 days, **L** = a week or more.

---

## 3. P0 — Reliability

These are not features. They are the floor that every feature stands on. A broken migration
journal, an auth contract the mobile client cannot consume, and user data trapped in the
database are all things that will eventually block work or cost data. Fixing them first makes
every later item cheaper.

---

### 3.1 `0.1` — Repair the Drizzle migration journal (`ISSUE-013`)

**Source:** `docs/KNOWN_ISSUES.md` `ISSUE-013`, `drizzle/` directory, `package.json` build script.

**Rubric:** Solara purpose 2 (protects the data the product exists to hold) · Roadmap 2
(unblocks any schema work) · Privacy/safety 2 (a bad migration can drop or corrupt member
data) · Architecture fit 2 (repairs the existing Drizzle path, adds nothing) · Maintenance 1
(one-time repair, small ongoing cost) · Reversibility 2 (journal/snapshot edits are
versioned and inspectable). **Total 11/12.**

**Effort:** S.

**Why now:** The journal (`drizzle/meta/_journal.json`) references migrations after `0007`,
but their snapshot files are missing. `0007_system_integrations.sql` sits orphaned while
`0007_silly_cyclops.sql` is the one that actually creates `system_integrations`. Because of
this, `db:generate` cannot be trusted, and the production build runs
`assert-production-schema.mjs` — every future schema change is blocked until this is fixed.

**Scope:**

- [ ] Read the full journal, list every referenced migration, and diff it against the SQL
      files and `meta/*_snapshot.json` that actually exist.
- [ ] Determine which migrations were applied to production (check the deployed schema, not
      assumptions) and which are orphaned.
- [ ] Reconcile: restore the missing snapshots from the migration SQL, or mark the journal
      entries so `db:generate` produces a correct next migration.
- [ ] Decide the fate of `0007_system_integrations.sql` — keep as documented no-op, or
      remove with a comment in `docs/DECISIONS.md`.
- [ ] Record the repair decision in `docs/DECISIONS.md`.
- [ ] Verify: `db:generate` produces a clean, expected empty-or-minimal diff.

**Do not:**

- Run `db:generate` or `db:migrate` against production until the journal is reconciled.
- Delete or rewrite migration SQL that may already be applied.
- Reorder existing journal entries.
- Touch `drizzle/meta/_journal.json` timestamps unless the repair itself requires it.

**Validation:** `npm run build` (which runs `assert-production-schema.mjs`) plus a
`db:generate` dry run showing no unintended schema drift. Review by `architect` + `deployer`
before any migration is applied.

---

### 3.2 `0.2` — Android auth contract (`ISSUE-015`)

**Source:** `docs/KNOWN_ISSUES.md` `ISSUE-015`, `mobile-app/`, `mobile-app/src/services`,
`mobile-app/docs/MOBILE_BACKEND_TODO.md`.

**Rubric:** Solara purpose 2 (the Android app is the primary target — it cannot work without
auth) · Roadmap 2 (explicitly next on the mobile track) · Privacy/safety 2 (a token contract
must not leak secrets into `EXPO_PUBLIC_*`) · Architecture fit 1 (needs a bridge between
Auth.js cookie sessions and a native client) · Maintenance 1 (one contract to own) ·
Reversibility 1 (server-side contract changes are harder to undo than a UI tweak).
**Total 9/12.**

**Effort:** M.

**Why now:** The Expo app is a real React Native client, but the backend authenticates with
Auth.js cookie sessions. The mobile app cannot present those cookies, so
`mobile-app/src/services` silently falls back to embedded preview data. Until there is a
server-owned token or session contract, the Android app is a demo, not a client.

**Scope:**

- [ ] Design the contract before writing code: bearer token issued by a server route that
      validates the existing Auth.js session, with expiry and revocation.
- [ ] Store the token in `expo-secure-store`, never in `EXPO_PUBLIC_*` and never in plain
      AsyncStorage.
- [ ] Implement one authenticated read path end to end (e.g. list members) and prove it
      returns real data, not preview fallback.
- [ ] Make the preview fallback explicit in the UI when the API is unreachable, instead of
      pretending it is live data.
- [ ] Document the contract in `mobile-app/docs/MOBILE_BACKEND_TODO.md` and
      `docs/DECISIONS.md`.

**Do not:**

- Put secrets, signing keys, or long-lived credentials in `EXPO_PUBLIC_*` variables.
- Hardcode cookies or session tokens in the client.
- Build the full mobile feature set before one path is proven.
- Change the web Auth.js session shape without `architect` review.

**Validation:** A real device or emulator request against the deployed API returning member
data; `npx tsc --noEmit` in `mobile-app`; `npm run build` on the web app to prove no
regression. Review by `architect` + `reviewer`.

---

### 3.3 `0.3` — Avatars to private object storage (`ISSUE-017`)

**Source:** `docs/KNOWN_ISSUES.md` `ISSUE-017`, `lib/db/schema.ts`, avatar handling in
`app/**`.

**Rubric:** Solara purpose 2 (avatars are part of member identity) · Roadmap 1 (future, not
blocking) · Privacy/safety 2 (moves private images out of row payloads and into controlled
storage) · Architecture fit 1 (needs a storage provider and an authorization boundary) ·
Maintenance 1 (new infrastructure to own) · Reversibility 1 (data migration needs a tested
rollback). **Total 8/12.**

**Effort:** L.

**Why now (but last of the P0s):** Avatars are bounded base64 data URLs stored inline in
Postgres. Every member row carries image bytes, every query pays for them, and backups grow
with them. Moving to private object storage with server-owned authorization is the right
long-term shape, but it is the riskiest of the three because it migrates real user data.

**Scope:**

- [ ] Define the storage contract: private bucket, signed URLs with short expiry, server
      authorization checks before issuing a URL.
- [ ] Write the migration and backfill plan first — including a rollback plan — before
      touching data.
- [ ] Implement upload, read, and delete against the new storage.
- [ ] Backfill existing avatars, verify a sample, then remove inline bytes only after the
      backfill is proven.
- [ ] Document the storage boundary in `docs/ARCHITECTURE.md` and `docs/DECISIONS.md`.

**Do not:**

- Write any migration to production without a tested backfill and rollback.
- Make buckets public.
- Delete inline avatar data until the backfill is verified.
- Log avatar bytes, signed URLs, or member identity in the same line.

**Validation:** Migration applied to a disposable database first; browser check that avatars
render for a test system; `npm run build` and `npx tsc --noEmit`. Review by `architect`,
`reviewer`, and `deployer`, with `qa` confirming rendering and fallback.

---

## 4. P1 — Pending UX decisions

These two items come from `docs/UX_DECISIONS.md`, which is explicit about its purpose:
*quality of life in daily use, not new features*, one change at a time. They are P1 because
they are small, already decided, and directly affect the first screen every member sees.

The document's immutable rules apply to both:

- No hierarchy between members.
- No new features inside a Mudança session.
- Do not redesign components that already work.
- Preserve the design system in `docs/PROJECT_STYLE_GUIDE.md`.
- Test on mobile before declaring done.

### 4.1 `1.1` — Home simplificada (Mudança 1)

**Source:** `docs/UX_DECISIONS.md`, `## Mudança 1 - Home simplificada` (line 12).
`docs/UX_NOTES.md` records the same reasoning from daily use.

**Rubric:** Solara purpose 2 (the home screen is where the system checks in) · Roadmap 2
(explicitly decided and pending) · Privacy/safety 1 (neutral) · Architecture fit 2 (pure
removal, no new code paths) · Maintenance 2 (deleting code reduces surface) · Reversibility 2
(the diff is easy to revert). **Total 11/12.**

**Effort:** S.

**Why now:** The home currently shows navigation cards (Front, Members, New note, History,
Friends) and a stats section that duplicate the sidebar and add noise to the first screen.
The decision document is unusually specific: *"Não adicionar nada novo. Só remover o que não
serve."* — remove, do not add.

**Scope:**

- [ ] Remove the nav cards block (Front, Members, New note, History, Friends).
- [ ] Remove the stats section.
- [ ] Keep the greeting, the Current front block (avatars + names + since time), and Recent
      notes exactly as they are.
- [ ] Delete only the now-unused imports and helpers; no other refactor.
- [ ] Verify the remaining layout at mobile width (≤ 390 px) and desktop.

**Do not:**

- Add replacement widgets, shortcuts, or "helpful" empty-state CTAs.
- Touch the Current front component or Recent notes beyond removing surrounding blocks.
- Change tokens, spacing scale, or typography.
- Rename routes or delete pages — this removes home-screen entry points, not features.

**Validation:** `npm run lint`, `npx tsc --noEmit`, `npm run build`; browser check of
`/` at desktop and mobile widths with a system that has a front and at least one note. Review
by `designer`, then `reviewer`.

### 4.2 `1.2` — Trocar front direto da lista de membros (Mudança 2, verify)

**Source:** `docs/UX_DECISIONS.md`, `## Mudança 2 - Trocar front direto da lista de membros`
(line 35).

**Rubric:** Solara purpose 2 (switching front is a core daily action) · Roadmap 2 (decided
and pending) · Privacy/safety 1 (neutral) · Architecture fit 2 (verifies an existing `+`
menu) · Maintenance 2 (no new code if it already works) · Reversibility 2 (verification only).
**Total 11/12.**

**Effort:** XS (verification; only fix if a gap is found).

**Why now:** This is the cheapest item in the plan. The member list already has a `+` menu
with "Add to front", "Set as front", "Sync to PK", and "No action". The task is to confirm
that menu fully satisfies Mudança 2 before writing anything new.

**Scope:**

- [ ] Confirm the `+` menu on `/members` exposes Add to front and Set as front for every
      non-archived member.
- [ ] Confirm both actions update the front and reflect on `/` without a manual refresh.
- [ ] Confirm archived members are excluded or visibly handled.
- [ ] Only if a gap exists: the smallest patch to close it, inside the existing menu.
- [ ] Record the outcome (verified or patched) in `docs/UX_DECISIONS.md` under Mudança 2.

**Do not:**

- Build a new switching UI, drag-and-drop, or a dedicated page.
- Change the `+` menu's existing options or labels.
- Add member hierarchy or "primary" concepts.

**Validation:** Manual check on desktop and mobile: switch front from `/members`, then
confirm `/` and the sidebar reflect it. If code changed, `npx tsc --noEmit` and
`npm run build`. Review by `qa`, then `reviewer` only if a patch was needed.

---

## 5. P2 — Fine-tuning

No new features live here. Every item tightens something that already exists and is
already reachable. These are the items that move the product from "works" to "feels
finished" without changing the shape of the app.

### 5.1 `2.1` — Privacy labels on sharing surfaces

**Source:** `docs/UX_NOTES.md:169` — "Friend sharing is important, but dangerous without
privacy labels and clear trust boundaries"; `app/(dashboard)/settings/privacy/page.tsx`
and `app/privacy/page.tsx` already exist.

**Rubric:** Solara purpose 2 (trust and consent are the product) · Roadmap 1 (not
scheduled, but directly adjacent) · Privacy/safety 2 (makes visibility explicit instead
of implied) · Architecture fit 2 (labels on existing routes) · Maintenance 2 (copy and
small UI only) · Reversibility 2 (additive text). **Total 11/12.**

**Effort:** S (labels and copy on two existing routes; no new mechanism).

**Why now:** Friend sharing already works, but nothing on the surface says what a friend
can and cannot see. For a plural system, an unexplained sharing surface is a trust debt.
Naming what is private and what is shared costs one pass and removes the ambiguity before
more people depend on it.

**Scope:**

- [ ] Add a short "What stays private / What you share" label block to
      `app/(dashboard)/settings/privacy/page.tsx`, written in the existing warm tone.
- [ ] Add the same plain-language statement to `app/privacy/page.tsx`.
- [ ] Keep the two texts consistent in wording; one source of copy, reused.
- [ ] Make the labels visible without opening a modal or expanding a section.

**Do not:**

- Build a new sharing mechanism, permissions matrix, or per-field visibility control.
- Change any default visibility or existing sharing behavior.
- Add analytics, tracking, or a consent banner.

**Validation:** Read both pages on desktop and mobile and confirm the labels render
without layout break. Copy review by `designer`. If code changed, `npx tsc --noEmit` and
`npm run build`.

### 5.2 `2.2` — Enforce the 14px typography floor

**Source:** `docs/PROJECT_STYLE_GUIDE.md:99`, `:257`, `:292` — 14px minimum body text.
Audit targets: dashboard labels, sidebar, settings captions, and metadata rows.

**Rubric:** Solara purpose 2 (readability is safety for a daily tool) · Roadmap 1
(polish, not scheduled) · Privacy/safety 1 (neutral) · Architecture fit 2 (token and
class corrections) · Maintenance 2 (no new code paths) · Reversibility 2 (revertible
class changes). **Total 9/12.**

**Effort:** S (audit plus targeted class fixes).

**Why now:** The floor already exists in the style guide but is not consistently applied.
Every size violation below 14px is a small readability tax paid on every visit, and the
fix is mechanical.

**Scope:**

- [ ] Audit rendered text on the main daily routes (`/`, `/members`, `/notes`, `/front`,
      `/settings`) for anything below 14px.
- [ ] Fix only violations using existing design tokens; no new sizes, no new scale.
- [ ] Re-check the fixed areas at mobile width.

**Do not:**

- Redesign typography, introduce a new type scale, or change heading sizes.
- Touch text that is intentionally decorative or inside an icon.
- Change spacing or layout while fixing size.

**Validation:** Visual check on desktop and mobile for each fixed route. Capture the
before/after pair for the reviewer. `npm run build`.

### 5.3 `2.3` — Bring touch targets to 44×44

**Source:** `docs/PROJECT_STYLE_GUIDE.md:258`, `:293` — 44×44 minimum touch target.
Audit targets: icon buttons, `+` menu rows, note actions, sidebar toggles.

**Rubric:** Solara purpose 2 (Android-first, touch-first) · Roadmap 1 (polish, not
scheduled) · Privacy/safety 1 (neutral) · Architecture fit 2 (padding and hit-area
changes only) · Maintenance 2 (localized CSS) · Reversibility 2 (easy revert). **Total
9/12.**

**Effort:** S (measure, then pad the offenders).

**Why now:** The Android APK is the primary target, and a control below 44×44 is a
mis-tap waiting to happen. The style guide already sets the bar; this closes the gap
between the rule and the implementation.

**Scope:**

- [ ] Measure interactive elements on the daily routes at mobile width.
- [ ] Pad or resize only the controls below 44×44, using existing spacing tokens.
- [ ] Keep visual size where the design depends on it; expand the hit area instead.
- [ ] Verify the `+` menu rows and note action buttons specifically.

**Do not:**

- Change icon sizes or visual weight to hit the target.
- Restructure layouts or introduce new components.
- Alter desktop-only controls that are already comfortably sized.

**Validation:** Mobile-width check with the device toolbar; tap each adjusted control
once. `npm run build`. Review by `qa`.

### 5.4 `2.4` — Empty, loading, and error states on daily routes

**Source:** `.craft/state-coverage.md`; `docs/UX_NOTES.md` daily-use observations.
Audit targets: `/`, `/members`, `/notes`, `/front`, `/front/history`, `/friends`,
`/notifications`.

**Rubric:** Solara purpose 2 (a blank screen reads as a broken app in a safe space) ·
Roadmap 1 (polish) · Privacy/safety 1 (neutral) · Architecture fit 2 (reuses existing
components and tone) · Maintenance 1 (touches several routes) · Reversibility 2
(localized JSX). **Total 9/12.**

**Effort:** M (seven routes, small per-route edits).

**Why now:** Empty and error states are where trust is won or lost. A first-run member
who sees an unexplained blank panel may conclude the app is broken rather than empty,
and the existing routes already have the components needed to fix it.

**Scope:**

- [ ] Walk each listed route in three conditions: no data, slow load, and a forced
      failure.
- [ ] Where a state is missing, add one short line of plain-language copy plus the
      existing primary action, using current components.
- [ ] Reuse the established tone and spacing; no new illustration system.
- [ ] Confirm loading never flashes a false empty state.

**Do not:**

- Add skeletons, spinners, or animations where a short static line already works.
- Introduce a toast library, error boundary framework, or new dependency.
- Rewrite routes that already handle all three states correctly.

**Validation:** Reproduce each state manually on desktop and mobile and capture the
result. `npx tsc --noEmit` and `npm run build`. Review by `qa` and `designer`.

### 5.5 `2.5` — Trim dashboard density on the home route

**Source:** `app/(dashboard)/page.tsx`; `docs/UX_DECISIONS.md` Mudança 1 (line 12).
This block is intentionally limited to what Mudança 1 does not already cover.

**Rubric:** Solara purpose 2 (calmer first screen) · Roadmap 1 (polish) · Privacy/safety
1 (neutral) · Architecture fit 2 (removal, not addition) · Maintenance 2 (less surface)
· Reversibility 2 (revertible block removal). **Total 9/12.**

**Effort:** S (remove or demote existing blocks; no new UI).

**Why now:** Mudança 1 removes the nav cards and stats row. What remains can still read
as a dashboard if secondary panels compete with the greeting and Current front. This
finishes the intent of the earlier change rather than adding to it.

**Scope:**

- [ ] Measure what is above the fold on a 390px-wide viewport after Mudança 1 lands.
- [ ] Demote or remove any remaining secondary panel that pushes the greeting or
      Current front below the fold.
- [ ] Keep Recent notes visible; it is the working entry point.
- [ ] Confirm the route still renders with an empty system and with archived members
      filtered out (`eq(members.isArchived, 0)`).

**Do not:**

- Re-introduce a stats row, activity feed, or chart under a different name.
- Change navigation structure, routing, or the sidebar.
- Add new data queries to compensate for removed panels.

**Validation:** Desktop and mobile screenshots before and after. Confirm no route or
query regressions. `npm run build`. Review by `designer` and `reviewer`.

### 5.6 `2.6` — Complete archive and unarchive flows

**Source:** `lib/db/schema.ts:201-206` (`isArchived`); `docs/ROADMAP.md`. Audit targets:
`/members` and any list that filters archived rows.

**Rubric:** Solara purpose 2 (reversible state is a safety property) · Roadmap 1
(partially shipped) · Privacy/safety 2 (archive must never destroy data) · Architecture
fit 2 (existing column and filters) · Maintenance 1 (touches several lists) ·
Reversibility 2 (state toggle). **Total 8/12.**

**Effort:** M (UI surface plus consistent filtering and restore path).

**Why now:** The column and filters exist, but if a member can be archived without a
clear restore path, the app offers a one-way door in a product that promises
reversibility. Finishing the flow is small and closes that gap.

**Scope:**

- [ ] Confirm every member-facing list applies the archived filter consistently.
- [ ] Confirm an archived member can be unarchived from a discoverable place, without
      a database console.
- [ ] State plainly in the UI that archiving preserves data and can be undone.
- [ ] Verify archived members do not appear in pickers, Current front suggestions, or
      note authorship selectors.

**Do not:**

- Add hard delete, cascading delete, or bulk purge.
- Add archive to entities that lack the column today.
- Change what archiving does to existing related records.

**Validation:** Archive and unarchive a test member, confirm data survives, confirm
presence and absence across the affected lists. `npx tsc --noEmit` and `npm run build`.
Review by `reviewer` and `qa`.

---

## 6. P3 — Small features

Two items only. Both are security features that were already named as future work in
`docs/DECISIONS.md` and `docs/IDEAS.md`; neither is a product direction change. They sit
in P3 because they are additive hardening, not because they are wrong. If P0–P2 consume
the available capacity, this section can stay unbuilt without leaving a correctness gap.

### 6.1 `3.1` — Passkeys as a second sign-in method

**Source:** `docs/DECISIONS.md:69` (passkeys recorded as future). Current sign-in lives in
`lib/` auth configuration and the Auth.js credentials flow; no WebAuthn dependency is
installed today.

**Rubric:** Solara purpose 2 (safer sign-in for members who share a device) · Roadmap 1
(recorded as future) · Privacy/safety 2 (removes password reuse from the threat model) ·
Architecture fit 1 (needs a new credential table plus Auth.js integration, which is a real
bridge) · Maintenance 1 (new credential lifecycle to maintain) · Reversibility 1 (once a
member enrolls, removing the feature strands the credential). **Total 8/12.**

**Effort:** L (schema addition, WebAuthn library, registration and assertion ceremonies,
recovery path, migration plan).

**Why now:** Only after P0 and P1 are closed. Sign-in works today; this raises the ceiling
rather than fixing a flaw, and it is the largest single chunk of work on this list.

**Scope:**

- [ ] Add a credential table with a forward-only migration, following the `ISSUE-013`
      reconciliation rule (do not run `db:generate` while snapshots are inconsistent).
- [ ] Register a passkey from settings, storing the credential public key and counter.
- [ ] Add "sign in with passkey" alongside the existing credentials form, never replacing it.
- [ ] Keep password sign-in permanently available as the recovery path.

**Do not:**

- Remove or deprecate password sign-in.
- Store resident keys, biometric templates, or anything the platform authenticator owns.
- Gate any existing route behind passkey enrollment.
- Ship without a tested recovery path for a lost device.

**Validation:** `npx tsc --noEmit` and `npm run build`. Manual enrollment and assertion
against a test account on one platform authenticator. Review by `architect`, `security`
standards, and `reviewer` before merge; deployer confirms the migration ordering.

### 6.2 `3.2` — TOTP two-factor authentication

**Source:** `docs/IDEAS.md` (2FA listed as a candidate). No TOTP dependency is installed.

**Rubric:** Solara purpose 2 (protects a shared-account product) · Roadmap 1 (backlog) ·
Privacy/safety 2 (a secret the member controls, not a phone number) · Architecture fit 1
(secret storage plus enrollment UI, small but security-sensitive) · Maintenance 1 (secret
rotation and recovery codes) · Reversibility 0 (an enrolled member must be able to disable
it, so the feature is only additive if the disable path ships with it). **Total 7/12.**

**Effort:** M (secret generation and storage, QR enrollment, verification step, recovery
codes, disable path).

**Why now:** Last on the list. It is genuinely optional and adds a per-sign-in step that
some members will not want. Build it only if passkeys land cleanly and members ask.

**Scope:**

- [ ] Store the TOTP secret encrypted at rest, never in plaintext and never in logs.
- [ ] Enrollment: show the QR code and require one valid code before enabling.
- [ ] Ship single-use recovery codes at enrollment time.
- [ ] Provide a self-service disable path that requires a valid code.
- [ ] Make 2FA opt-in per account, never enforced system-wide.

**Do not:**

- Log the secret, the QR payload, or any generated code.
- Use SMS as a factor.
- Enforce 2FA for every member of a system.
- Ship enrollment without a working disable path on day one.

**Validation:** `npx tsc --noEmit` and `npm run build`. Enroll, sign out, sign in with a
code, use a recovery code, then disable. Confirm the secret never appears in logs. Review
by `architect` and `reviewer`; `security` standards apply.

---

## 7. Recommended execution order

The order below is chosen so the riskiest assumption is tested first and the cheapest
verifications land before the changes that cost real time.

| Step | Item | Why here |
| --- | --- | --- |
| 1 | `0.1` (`3.1` §3) | Highest-scoring item, and it unblocks confidence in every later migration. |
| 2 | `1.2` (`4.2`) | Pure verification. Cheap. Confirms the `+` menu gap is real or not before touching `/members`. |
| 3 | `1.1` (`4.1`) | Simplifies the home surface; the rest of the polish lands on a calmer page. |
| 4 | `2.1` (`5.1`) | Privacy labels. Highest-value polish item and self-contained. |
| 5 | `2.2` / `2.3` (`5.2`, `5.3`) | Design-system floors. Mechanical, can be reviewed together. |
| 6 | `2.5` (`5.5`) | Dashboard density, measured after Mudança 1 has already removed panels. |
| 7 | `0.2` (`3.2` §3) | Expo token contract. Needs a backend decision, so it comes after the fast wins. |
| 8 | `2.4` (`5.4`) | Empty/loading/error states across routes; larger surface, do it when the pages are stable. |
| 9 | `2.6` (`5.6`) | Archive/unarchive completion. Touches many lists; do it once the lists are settled. |
| 10 | `0.3` (`3.3` §3) | Avatar storage migration. Largest P0 by effort; needs a migration and rollback plan. |
| 11 | `3.1` / `3.2` (`6.1`, `6.2`) | Optional hardening. Only after everything above is merged and verified. |

Two rules govern the sequence:

1. **One migration at a time.** `0.1` must be merged and its state reconciled before `0.3`
   starts, and both before `3.1`. Never stack two schema changes in flight.
2. **Verification items never block.** `1.2` and `2.5` are measurement tasks; if they show
   nothing needs changing, close them and move on without ceremony.

---

## 8. Explicit non-goals

These were considered and are deliberately excluded from this plan. They are recorded so
that a later reader does not mistake the omission for an oversight.

| Non-goal | Why it is excluded |
| --- | --- |
| Restoring chat | Removed intentionally on 2026-07-09 (`docs/CHANGELOG.md`). `docs/ROADMAP.md:285` still mentions it and is stale; the chat tables are kept on purpose. |
| Partner feature | Removed on 2026-07-12. Not a candidate for return. |
| Ranking members by activity | Violates the immutable rule against hierarchy between members (`docs/UX_DECISIONS.md:57-63`). |
| Note authorship / attribution | Same rule. Authorship creates a visible hierarchy. Do not add it under a different name. |
| Discreet mode | Not requested by members and conflicts with the calm, single-surface home. |
| Biometrics as a functional gate | The Android build may use platform biometrics for unlock, but no feature may depend on it; that would break the website and PWA paths. |
| Dropping the unused chat tables | Destruction without benefit. Leave them. |
| A member "status" field | Not in the data model, not in `docs/UX_DECISIONS.md`, and it edges toward hierarchy. |
| Declaring a P0 issue "resolved" by editing docs | `ISSUE-013`, `ISSUE-015`, and `ISSUE-017` are only closed by code plus validation evidence. |

---

## 9. Phase validation matrix

The minimum proof required before a phase is called done. Do not substitute documentation
for evidence when runtime behavior changed (`docs/AGENT_HARNESS.md` §8).

| Phase | Minimum validation | Stronger validation |
| --- | --- | --- |
| P0 | `npm run build` plus the per-item validation in §3; migration state inspected before and after `0.1` and `0.3`. | `npx tsc --noEmit`, route smoke test, deployer sign-off on migration ordering. |
| P1 | Mobile and desktop screenshots of the home surface; `npm run build`. | Browser check of the `+` menu path end to end; reviewer sign-off. |
| P2 | `npm run build`, plus a visual pass at 390px and at desktop width. | Keyboard and screen-reader pass on the changed components; `qa` sign-off on the archive flow. |
| P3 | `npx tsc --noEmit`, `npm run build`, and the manual enrollment flows in §6. | Security review plus deployer confirmation that migrations are ordered correctly. |

Cross-phase rules:

- No phase merges with a failing build.
- No schema change merges without a stated apply plan, even in P0.
- No P0 item is closed without a command output that shows the fix, not just a diff.
- Screenshots are evidence only when they are from the current commit, not a mock.

---

## 10. Open questions

These need a decision before the affected item can start. They are not blockers for the
plan itself.

1. **`0.1` migration reconciliation** — Which snapshot state is authoritative: the journal
   entries after `0007`, or the existing snapshots? Answer from the deployed database, not
   from the files, before running `db:generate`.
2. **`0.2` Expo token contract** — Should the mobile client receive a short-lived server
   token or a session cookie bridge? This is an architecture decision and needs `architect`
   plus `deployer` before implementation.
3. **`0.3` avatar storage** — Which private object store, and does the rollback path keep
   the base64 column readable during the backfill? Both answers belong in a migration note
   before code is written.
4. **`1.1` home surface** — Confirm with the project owner that removing the nav cards and
   stats row is the intended Mudança 1 result, since it changes what members see first.
5. **`2.5` dashboard density** — After Mudança 1, is anything still above the fold that
   should not be? This is a measurement question, not a design debate.
6. **`3.1` passkey recovery** — If a member loses the device, is password sign-in enough as
   recovery, or is a second admin-approved reset needed? Answer before enrollment ships.

---

## Status

- Plan written: 2026-12-07 against `master` @ `022bbe6`.
- Nothing in this document has been implemented.
- No production code, schema, migration, or configuration was changed to produce it.
- Next action requires explicit approval of a specific item; pick one from §7, not the
  whole list.

## Aplicação na versão web em 8 de dezembro

- O gerador PostgreSQL reconheceu as 30 tabelas e gerou zero alterações. Também recriamos um banco descartável com o journal e o SQL histórico de hardening. O gate do build confirmou o marcador esperado e a coluna da nota fixada nesse banco.
- P1 e P2 foram adaptados ao produto atual. O Início perdeu atalhos duplicados e três consultas de contagem. A lista de membros usa o gesto de adicionar ou remover da frente. A versão web ganhou arquivamento reversível, identificação de membros arquivados no histórico e explicações de compartilhamento em três idiomas. As rotas diárias receberam ajustes de leitura, toque e estados de erro.
- O escopo de infraestrutura e os itens opcionais de autenticação estão detalhados na [revisão técnica](WEB_UPDATE_REVIEW.md). Esta entrega usa os serviços atuais. A migração para Rust segue em sua própria branch.
