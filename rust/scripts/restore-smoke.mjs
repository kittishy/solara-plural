// Authenticated seed/check smoke for the native pg_dump/pg_restore rehearsal
// (scripts/restore-rehearsal.sh). Disposable CI/local databases only: the
// account below is a synthetic fixture created by this script in mode "seed"
// and authenticated again in mode "check" against the restored database.
// Never print the password, cookies, or a DSN. Node >= 19 (global fetch).

import { readFile, writeFile } from "node:fs/promises";

const MODE = process.argv[2];
const BASE = process.env.RESTORE_SMOKE_BASE_URL || "";
const STATE = process.env.RESTORE_SMOKE_STATE || "";
if (!["seed", "check"].includes(MODE) || !BASE || !STATE) {
  console.error("usage: restore-smoke.mjs seed|check (RESTORE_SMOKE_BASE_URL, RESTORE_SMOKE_STATE required)");
  process.exit(64);
}

// Test-only fixture for a disposable database; not a real credential.
const ACCOUNT = {
  name: "Restore CI System",
  email: "restore-ci@sample.test",
  password: "restore-ci-synthetic-pass-789",
  description: "synthetic pg_restore rehearsal",
  accountType: "system",
};
const MEMBER_1 = {
  name: "Restore CI Member One",
  pronouns: "ela/dela",
  role: "host",
  color: "#2f7d5b",
  description: "first synthetic member (restore rehearsal)",
  notes: "member one note (restore rehearsal)",
  tags: ["restore-tag-a", "restore-tag-b"],
};
const MEMBER_2 = {
  name: "Restore CI Member Two",
  pronouns: "ele/dele",
  role: "cofront",
  color: "#3355aa",
  description: "second synthetic member (restore rehearsal)",
  notes: "member two note (restore rehearsal)",
  tags: ["restore-tag-c"],
};
const MEMBER_3 = {
  name: "Restore CI Member Three",
  pronouns: "elu/delu",
  role: "member",
  color: "#aa5533",
  description: "created after restore (writable smoke)",
  notes: "member three note (post-restore write)",
  tags: ["restore-tag-d"],
};
const FRONT_NOTE = "front note (restore rehearsal)";
const NOTE = {
  title: "Restore CI Note",
  content: "conteudo sintetico pg_restore 789",
  category: "qa-restore-ci",
  isPrivate: true,
  isPinned: true,
};

function fail(step, detail) {
  console.error(`FAIL ${step}: ${detail}`);
  process.exit(1);
}

async function req(method, path, { cookie = "", body } = {}) {
  const headers = {};
  if (body !== undefined) headers["content-type"] = "application/json";
  if (cookie) headers.cookie = cookie;
  const res = await fetch(BASE + path, {
    method,
    headers,
    body: body !== undefined ? JSON.stringify(body) : undefined,
    redirect: "manual",
  });
  const text = await res.text();
  let json = null;
  try {
    json = JSON.parse(text);
  } catch {
    /* plain-text bodies (e.g. /health) are fine */
  }
  return { status: res.status, json, headers: res.headers };
}

function cookieFrom(res) {
  const setCookies =
    typeof res.headers.getSetCookie === "function" ? res.headers.getSetCookie() : [];
  if (setCookies.length) return setCookies.map((c) => c.split(";")[0]).join("; ");
  const single = res.headers.get("set-cookie");
  return single ? single.split(";")[0] : "";
}

function expect(step, cond, detail) {
  if (!cond) fail(step, detail);
  console.log(`PASS ${step}`);
}

const unwrap = (json) => json?.data?.data ?? json?.data ?? null;

async function login() {
  const r = await req("POST", "/api/auth/login", {
    body: { email: ACCOUNT.email, password: ACCOUNT.password },
  });
  expect("login", r.status >= 200 && r.status < 300, `status=${r.status}`);
  const cookie = cookieFrom(r);
  expect("login cookie issued", cookie.length > 0, "no session cookie");
  return cookie;
}

async function readAll(cookie, noteId) {
  const members = unwrap((await req("GET", "/api/members", { cookie })).json);
  const front = unwrap((await req("GET", "/api/front", { cookie })).json);
  const notes = unwrap((await req("GET", "/api/notes", { cookie })).json);
  const pinned = unwrap((await req("GET", "/api/notes/pinned", { cookie })).json);
  const note = noteId
    ? unwrap((await req("GET", `/api/notes/${noteId}`, { cookie })).json)
    : null;
  return { members, front, notes, pinned, note };
}

async function seed() {
  const unauth = await req("GET", "/api/members");
  expect("unauthenticated members rejected", unauth.status === 401, `status=${unauth.status}`);

  const reg = await req("POST", "/api/register", { body: ACCOUNT });
  expect("register synthetic account", reg.status === 201, `status=${reg.status}`);

  const cookie = await login();

  const m1r = await req("POST", "/api/members", { cookie, body: MEMBER_1 });
  expect("create member 1", m1r.status === 201, `status=${m1r.status}`);
  const m2r = await req("POST", "/api/members", { cookie, body: MEMBER_2 });
  expect("create member 2", m2r.status === 201, `status=${m2r.status}`);
  const m1 = unwrap(m1r.json);
  const m2 = unwrap(m2r.json);
  expect("member ids returned", Boolean(m1?.id && m2?.id), "missing member id");

  const frontR = await req("POST", "/api/front", {
    cookie,
    body: {
      memberIds: [m1.id, m2.id],
      memberTiers: { [m1.id]: "primary", [m2.id]: "cofront" },
      note: FRONT_NOTE,
    },
  });
  expect("create front", frontR.status === 201, `status=${frontR.status}`);

  const noteR = await req("POST", "/api/notes", {
    cookie,
    body: { ...NOTE, memberId: m1.id },
  });
  expect("create pinned note", noteR.status === 201, `status=${noteR.status}`);
  const note = unwrap(noteR.json);
  expect("note id returned", Boolean(note?.id), "missing note id");

  const read = await readAll(cookie, note.id);
  const memberList = Array.isArray(read.members) ? read.members : read.members?.data;
  expect("members readable after seed", Array.isArray(memberList) && memberList.length === 2,
    `count=${Array.isArray(memberList) ? memberList.length : "?"}`);

  const state = {
    memberIds: [m1.id, m2.id],
    memberNames: [MEMBER_1.name, MEMBER_2.name],
    front: {
      id: read.front?.id ?? null,
      startedAt: read.front?.startedAt ?? null,
      createdAt: read.front?.createdAt ?? null,
      endedAt: read.front?.endedAt ?? null,
      note: read.front?.note ?? null,
      memberIds: read.front?.memberIds ?? null,
      memberTiers: read.front?.memberTiers ?? null,
    },
    note: {
      id: note.id,
      title: read.note?.title ?? null,
      content: read.note?.content ?? null,
      category: read.note?.category ?? null,
      memberId: read.note?.memberId ?? null,
      isPrivate: read.note?.isPrivate ?? null,
      isPinned: read.note?.isPinned ?? null,
      createdAt: read.note?.createdAt ?? null,
      updatedAt: read.note?.updatedAt ?? null,
    },
    pinnedId: (Array.isArray(read.pinned) ? read.pinned[0] : read.pinned?.data?.[0])?.id ?? note.id,
  };
  expect("front id captured", Boolean(state.front.id), "missing front id");
  expect("note content round-trips", state.note.content === NOTE.content, "content mismatch");
  await writeFile(STATE, JSON.stringify(state, null, 2), "utf8");
  console.log(`SEED_OK members=${state.memberIds.join(",")} front=${state.front.id} note=${state.note.id}`);
}

async function check() {
  const state = JSON.parse(await readFile(STATE, "utf8"));

  const unauth = await req("GET", "/api/members");
  expect("unauthenticated members rejected (restored)", unauth.status === 401, `status=${unauth.status}`);

  const cookie = await login();
  const read = await readAll(cookie, state.note.id);

  const memberList = Array.isArray(read.members) ? read.members : read.members?.data;
  expect("restored members count", Array.isArray(memberList) && memberList.length === 2,
    `count=${Array.isArray(memberList) ? memberList.length : "?"}`);
  const byId = new Map((memberList || []).map((m) => [m.id, m]));
  for (let i = 0; i < state.memberIds.length; i++) {
    const m = byId.get(state.memberIds[i]);
    expect(`restored member ${i + 1} name`, m?.name === state.memberNames[i], `got=${m?.name ?? "missing"}`);
  }

  const eq = (label, actual, expected) =>
    expect(`restored ${label}`, JSON.stringify(actual) === JSON.stringify(expected),
      `expected=${JSON.stringify(expected)} got=${JSON.stringify(actual)}`);
  eq("front.id", read.front?.id, state.front.id);
  eq("front.startedAt", read.front?.startedAt, state.front.startedAt);
  eq("front.createdAt", read.front?.createdAt, state.front.createdAt);
  eq("front.endedAt", read.front?.endedAt, state.front.endedAt);
  eq("front.note", read.front?.note, state.front.note);
  eq("front.memberIds", read.front?.memberIds, state.front.memberIds);
  eq("front.memberTiers", read.front?.memberTiers, state.front.memberTiers);
  eq("note.title", read.note?.title, state.note.title);
  eq("note.content", read.note?.content, state.note.content);
  eq("note.category", read.note?.category, state.note.category);
  eq("note.memberId", read.note?.memberId, state.note.memberId);
  eq("note.isPrivate", read.note?.isPrivate, state.note.isPrivate);
  eq("note.isPinned", read.note?.isPinned, state.note.isPinned);
  eq("note.createdAt", read.note?.createdAt, state.note.createdAt);
  eq("note.updatedAt", read.note?.updatedAt, state.note.updatedAt);
  eq("pinned note id", (Array.isArray(read.pinned) ? read.pinned[0] : read.pinned?.data?.[0])?.id ?? state.note.id, state.pinnedId);

  // Writable smoke: the restored database accepts authenticated writes.
  const m3r = await req("POST", "/api/members", { cookie, body: MEMBER_3 });
  expect("create member 3 on restored db", m3r.status === 201, `status=${m3r.status}`);
  const after = unwrap((await req("GET", "/api/members", { cookie })).json);
  const afterList = Array.isArray(after) ? after : after?.data;
  expect("restored db readable after write", Array.isArray(afterList) && afterList.length === 3,
    `count=${Array.isArray(afterList) ? afterList.length : "?"}`);
  console.log("CHECK_OK authenticated smoke passed on restored database");
}

if (MODE === "seed") await seed();
else await check();
