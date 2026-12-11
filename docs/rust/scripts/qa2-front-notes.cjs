// QA2 homologation probe: front/note persistence across re-login, pool
// concurrency burst, first-observed-request timings, admin authorization.
// Synthetic accounts only. Never point this at the public Solara app.
//
// Registration quota is shared with the import probe (5/hour per IP), so this
// script registers AT MOST ONE account per run, and registers none when
// QA2_EMAIL/QA2_PASSWORD are set (reuse of an existing synthetic account).
// Output is sanitized JSON: statuses, booleans and timings only — never the
// email, password, cookie, system/member ids, or note/front contents.
//
// Timings are first-observed wall-clock values from this client. They are NOT
// a cold-start claim: there is no server instrumentation (no Server-Timing
// header is emitted by the deployed worker), so warm/cold cannot be told apart.
const assert = require("node:assert/strict");
const { randomUUID } = require("node:crypto");

const ORIGIN = process.argv[2] || "https://solara-rust-db-qa2.vercel.app";
assert.ok(
  ["https://solara-rust-db-qa2.vercel.app", "http://127.0.0.1:39180"].includes(ORIGIN),
  "refusing non-QA origin",
);

const evidence = { origin: ORIGIN, checks: {}, timingsMs: {}, failures: [] };
const check = (name, ok, detail) => {
  evidence.checks[name] = ok ? "pass" : "FAIL";
  if (!ok) evidence.failures.push(detail ? `${name}: ${detail}` : name);
};

async function timed(label, fn) {
  const start = performance.now();
  const res = await fn();
  evidence.timingsMs[label] = Math.round(performance.now() - start);
  return res;
}

function cookieOf(res) {
  const list = typeof res.headers.getSetCookie === "function" ? res.headers.getSetCookie() : [];
  const raw = list[0] || res.headers.get("set-cookie") || "";
  const pair = raw.split(";")[0];
  return pair.includes("=") ? pair : "";
}

async function main() {
  const reuse = Boolean(process.env.QA2_EMAIL && process.env.QA2_PASSWORD);
  const credentials = reuse
    ? { email: process.env.QA2_EMAIL, password: process.env.QA2_PASSWORD }
    : {
        name: "Synthetic QA2 probe",
        email: `${randomUUID()}@example.invalid`,
        password: randomUUID(),
        accountType: "system",
      };
  const marker = randomUUID();

  // First observed requests (no cold-start inference — see header note).
  const health = await timed("first_health", () =>
    fetch(`${ORIGIN}/health`, { redirect: "manual" }));
  check("health_first_observed", health.status === 200, `status=${health.status}`);

  const anonNotes = await timed("anon_notes", () =>
    fetch(`${ORIGIN}/api/notes`, { redirect: "manual" }));
  check("anon_notes_401", anonNotes.status === 401, `status=${anonNotes.status}`);
  for (const [label, path] of [
    ["anon_admin_users", "/api/admin/users"],
    ["anon_admin_metrics", "/api/admin/metrics"],
  ]) {
    const r = await fetch(`${ORIGIN}${path}`, { redirect: "manual" });
    check(`${label}_401`, r.status === 401, `status=${r.status}`);
  }

  // Exactly one registration attempt when not reusing an account. A 429 here
  // means the shared quota is exhausted (possibly by the import probe) —
  // report and stop; never retry registration.
  if (!reuse) {
    const reg = await timed("register", () =>
      fetch(`${ORIGIN}/api/register`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(credentials),
      }));
    check("register_201", reg.status === 201, `status=${reg.status}`);
    if (reg.status !== 201) {
      evidence.blocked = "registration refused; shared quota may be exhausted — not retried";
      console.log(JSON.stringify(evidence, null, 2));
      process.exitCode = 1;
      return;
    }
  } else {
    evidence.checks.register_reused_existing_account = "pass";
  }

  const login = async (password) =>
    fetch(`${ORIGIN}/api/auth/login`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ email: credentials.email, password }),
      redirect: "manual",
    });

  const wrong = await timed("login_wrong_password", () => login("definitely-wrong-password"));
  check("login_wrong_password_401", wrong.status === 401, `status=${wrong.status}`);

  const loginRes = await timed("login", () => login(credentials.password));
  const cookie1 = cookieOf(loginRes);
  check("login_204_with_cookie", loginRes.status === 204 && Boolean(cookie1), `status=${loginRes.status}`);

  const authed = (path, init = {}) =>
    fetch(`${ORIGIN}${path}`, {
      ...init,
      headers: { ...(init.headers || {}), cookie: cookie1, "content-type": "application/json" },
      redirect: "manual",
    });

  // Member -> front (with note) -> note.
  const memberRes = await timed("member_create", () =>
    authed("/api/members", {
      method: "POST",
      body: JSON.stringify({ name: `QA2 Member ${marker.slice(0, 8)}`, tags: [] }),
    }));
  const memberJson = await memberRes.json().catch(() => ({}));
  const memberId = memberJson?.data?.id;
  check("member_create_201", memberRes.status === 201 && typeof memberId === "string" && memberId.length > 0,
    `status=${memberRes.status}`);

  const frontNote = `QA2 front ${marker}`;
  const frontRes = await timed("front_create", () =>
    authed("/api/front", {
      method: "POST",
      body: JSON.stringify({ memberIds: [memberId], note: frontNote }),
    }));
  const frontJson = await frontRes.json().catch(() => ({}));
  check("front_create_201_note_roundtrip",
    frontRes.status === 201 && frontJson?.data?.note === frontNote,
    `status=${frontRes.status}`);

  const noteContent = `QA2 note ${marker}`;
  const noteRes = await timed("note_create", () =>
    authed("/api/notes", {
      method: "POST",
      body: JSON.stringify({ title: "QA2 probe", content: noteContent }),
    }));
  const noteJson = await noteRes.json().catch(() => ({}));
  check("note_create_201",
    noteRes.status === 201 && noteJson?.data?.content === noteContent,
    `status=${noteRes.status}`);

  // Pool concurrency: 30 parallel authenticated reads against the serverless
  // pool (1 connection per instance in rust/server/src/lib.rs). Read-only.
  const burstPaths = ["/api/front", "/api/notes?limit=5", "/api/members?limit=5"];
  const burstStart = performance.now();
  const burst = await Promise.all(
    Array.from({ length: 30 }, (_, i) => {
      const s = performance.now();
      return authed(burstPaths[i % burstPaths.length])
        .then((r) => ({ status: r.status, ms: performance.now() - s }))
        .catch(() => ({ status: 0, ms: performance.now() - s }));
    }),
  );
  const burstWall = Math.round(performance.now() - burstStart);
  const okCount = burst.filter((b) => b.status === 200).length;
  const latencies = burst.map((b) => b.ms).sort((a, b) => a - b);
  evidence.poolBurst = {
    requests: burst.length,
    status200: okCount,
    otherStatuses: burst.filter((b) => b.status !== 200).map((b) => b.status),
    wallMs: burstWall,
    p50Ms: Math.round(latencies[Math.floor(latencies.length / 2)]),
    maxMs: Math.round(latencies[latencies.length - 1]),
  };
  check("pool_burst_all_200", okCount === burst.length, `200s=${okCount}/${burst.length}`);

  // Admin authorization for the synthetic non-admin session.
  for (const [label, path] of [
    ["auth_admin_users", "/api/admin/users"],
    ["auth_admin_metrics", "/api/admin/metrics"],
  ]) {
    const r = await authed(path);
    check(`${label}_403`, r.status === 403, `status=${r.status}`);
  }

  // Persistence across logout + fresh login (new session cookie).
  const logout = await authed("/api/auth/logout", { method: "POST", body: "{}" });
  check("logout_204", logout.status === 204, `status=${logout.status}`);

  const relogin = await timed("relogin", () => login(credentials.password));
  const cookie2 = cookieOf(relogin);
  check("relogin_204_with_cookie", relogin.status === 204 && Boolean(cookie2), `status=${relogin.status}`);

  const authed2 = (path) =>
    fetch(`${ORIGIN}${path}`, { headers: { cookie: cookie2 }, redirect: "manual" });

  const frontAfter = await (await authed2("/api/front")).json().catch(() => ({}));
  check("front_persists_after_relogin",
    frontAfter?.data?.note === frontNote && frontAfter?.data?.memberIds?.includes(memberId),
    "front note/member mismatch after re-login");

  const notesAfter = await (await authed2("/api/notes?limit=10")).json().catch(() => ({}));
  const persisted = Array.isArray(notesAfter?.data)
    ? notesAfter.data.some((n) => n.content === noteContent)
    : false;
  check("note_persists_after_relogin", persisted, "created note not found after re-login");

  console.log(JSON.stringify(evidence, null, 2));
  if (evidence.failures.length) process.exitCode = 1;
}

main().catch((error) => {
  evidence.failures.push(`probe_error: ${error.message}`);
  console.log(JSON.stringify(evidence, null, 2));
  process.exitCode = 1;
});
