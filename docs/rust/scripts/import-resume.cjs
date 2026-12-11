// Resumable-import contract probe (API level). The browser happy path is
// covered by import-browser.cjs; this probe covers what a browser cannot
// show: interruption + resume from partial server state, byte-identical
// repetition, out-of-order/conflicting chunks, concurrent duplicates and
// completes, the 2-incomplete / 64-total upload quotas, cross-account
// isolation, and (optionally) expiration of uploads and receipts.
//
// Destructive synthetic QA only: loopback origins are accepted and nothing
// else, two throwaway accounts are registered with random credentials, and
// all bundles are synthetic. Never point this at production.
//
// Usage:
//   node docs/rust/scripts/import-resume.cjs [origin]
//   origin defaults to http://127.0.0.1:39180 and must be loopback.
//
// Expiration cannot be waited out (1 h uploads, 24 h receipts), so that
// scenario is enabled by SOLARA_TEST_DATABASE_URL pointing at the same
// disposable PostgreSQL the server uses; the probe then moves expires_at
// into the past through a `pg` client. The driver is resolved from
// IMPORT_RESUME_PG_MODULE, else NODE_PATH, else a plain `pg` install next
// to the probe's node_modules search path. Without the env var the scenario
// is reported as SKIP, never as PASS. The database name must contain
// "test", "qa" or "synthetic" and the host must be loopback.
"use strict";

const assert = require("node:assert/strict");
const { randomUUID } = require("node:crypto");

const CHUNK = 1024 * 1024;
const MAX_TOTAL = 16 * CHUNK;

function originUrl() {
  const raw = process.argv[2] || process.env.IMPORT_RESUME_ORIGIN || "http://127.0.0.1:39180";
  const url = new URL(raw);
  assert.equal(url.protocol, "http:", `refusing non-http origin ${raw}`);
  assert.ok(
    ["127.0.0.1", "localhost", "::1"].includes(url.hostname),
    `refusing non-loopback origin ${raw}; synthetic QA only`,
  );
  return url.origin;
}

class Client {
  constructor(origin) {
    this.origin = origin;
    this.cookies = [];
  }

  async request(method, path, body) {
    const headers = { "content-type": "application/json" };
    if (this.cookies.length) headers.cookie = this.cookies.join("; ");
    const response = await fetch(this.origin + path, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const setCookies = response.headers.getSetCookie
      ? response.headers.getSetCookie()
      : [response.headers.get("set-cookie")].filter(Boolean);
    for (const line of setCookies) {
      const pair = line.split(";")[0].trim();
      const name = pair.split("=")[0];
      this.cookies = this.cookies.filter((cookie) => !cookie.startsWith(`${name}=`));
      if (!/=\s*$/.test(pair)) this.cookies.push(pair);
    }
    const text = await response.text();
    let json = null;
    try { json = JSON.parse(text); } catch { /* 204s and plain bodies */ }
    return { status: response.status, json, text };
  }

  async registerAndLogin(credentials, label) {
    const registered = await this.request("POST", "/api/register", credentials);
    assert.equal(registered.status, 201, `${label} register: ${registered.status} ${registered.text}`);
    await this.login(credentials, label);
  }

  async login(credentials, label) {
    const logged = await this.request("POST", "/api/auth/login", {
      email: credentials.email,
      password: credentials.password,
    });
    assert.equal(logged.status, 204, `${label} login: ${logged.status} ${logged.text}`);
    assert.ok(this.cookies.length, `${label} login set no session cookie`);
  }
}

function syntheticAccount(label) {
  return {
    label,
    credentials: {
      name: `Synthetic resume QA ${label}`,
      email: `${randomUUID()}@example.invalid`,
      password: randomUUID(),
    },
    client: null,
  };
}

// A bundle of exactly `total` bytes carrying one member. The server counts
// bytes, not padding, so the member survives while chunking is exercised
// at the exact 1 MiB boundaries the browser client uses.
function bundleWithMember(name, total) {
  const skeleton = JSON.stringify({ members: [{ name }], padding: "" });
  const padding = total - Buffer.byteLength(skeleton);
  assert.ok(padding >= 0, `bundle target ${total} smaller than skeleton`);
  const text = skeleton.replace('"padding":""', `"padding":"${"x".repeat(padding)}"`);
  const bytes = Buffer.from(text, "utf8");
  assert.equal(bytes.length, total);
  return bytes;
}

function chunkAt(bytes, index) {
  return bytes.subarray(index * CHUNK, Math.min(bytes.length, (index + 1) * CHUNK));
}

function putChunk(client, id, index, bytes, totalBytes = bytes.length) {
  return client.request("PUT", `/api/import/uploads/${id}/${index}`, {
    totalBytes,
    chunk: Buffer.from(bytes).toString("base64"),
  });
}

function complete(client, id) {
  return client.request("POST", `/api/import/uploads/${id}/complete`, {});
}

async function memberCount(client, name) {
  const exported = await client.request("GET", "/api/export");
  assert.equal(exported.status, 200, `export: ${exported.status}`);
  return exported.json.members.filter((member) => member.name === name).length;
}

function expectStatus(result, status, label) {
  assert.equal(result.status, status, `${label}: expected ${status}, got ${result.status} ${result.text}`);
  return result;
}

async function scenarioValidation(client) {
  const id = randomUUID();
  expectStatus(await putChunk(client, id, 0, Buffer.from("{}"), MAX_TOTAL + 1), 400, "total above 16 MiB");
  expectStatus(await putChunk(client, id, 1, Buffer.from("x"), 100), 400, "index beyond total");
  expectStatus(await putChunk(client, id, 0, Buffer.from("short"), 2 * CHUNK), 400, "short non-final chunk");
  const badBase64 = await client.request("PUT", `/api/import/uploads/${id}/0`, {
    totalBytes: 2 * CHUNK,
    chunk: "%%%not-base64%%%",
  });
  expectStatus(badBase64, 400, "invalid base64");
  const badId = await client.request("PUT", "/api/import/uploads/not-a-uuid/0", {
    totalBytes: CHUNK,
    chunk: Buffer.alloc(CHUNK).toString("base64"),
  });
  expectStatus(badId, 400, "malformed upload id");
  // A full 1 MiB chunk is ~1.4 MB of JSON and fits the chunk body limit;
  // a larger claimed chunk must be refused by that limit (413), not stored.
  const oversized = await client.request("PUT", `/api/import/uploads/${id}/0`, {
    totalBytes: 2 * CHUNK,
    chunk: Buffer.alloc(1_100_000, 0x61).toString("base64"),
  });
  expectStatus(oversized, 413, "chunk body over the route limit");
  console.log("PASS validation: oversized total, bad index, short chunk, bad base64, bad id, body limit");
}

async function scenarioResume(origin, account) {
  const total = 2 * CHUNK + 12_345;
  const member = `Synthetic resume ${randomUUID()}`;
  const bytes = bundleWithMember(member, total);
  const id = randomUUID();
  const client = account.client;

  const anonymous = new Client(origin);
  expectStatus(await putChunk(anonymous, id, 0, chunkAt(bytes, 0), total), 401, "chunk without session");
  expectStatus(await complete(anonymous, id), 401, "complete without session");

  expectStatus(await putChunk(client, id, 0, chunkAt(bytes, 0), total), 204, "chunk 0");
  expectStatus(await putChunk(client, id, 2, chunkAt(bytes, 2), total), 409, "chunk 2 before chunk 1");
  // Bytes sent at the next expected index are the chunk itself: the server
  // has no reference copy to compare against, so corruption is only
  // detectable on replay, once the index has been acknowledged.
  const corrupted = Buffer.from(chunkAt(bytes, 1));
  corrupted[0] ^= 0xff;
  expectStatus(await putChunk(client, id, 1, chunkAt(bytes, 1), total), 204, "chunk 1");
  expectStatus(await putChunk(client, id, 1, chunkAt(bytes, 1), total), 204, "chunk 1 repeated byte-identical");
  expectStatus(await putChunk(client, id, 1, corrupted, total), 409, "chunk 1 replayed with different bytes");
  expectStatus(await putChunk(client, id, 0, chunkAt(bytes, 0), total), 204, "chunk 0 replayed");
  expectStatus(
    await putChunk(client, id, 0, chunkAt(bytes, 0), total - 1),
    409,
    "same id with a different totalBytes",
  );
  expectStatus(await complete(client, id), 409, "complete before the last chunk");

  // Interruption: the client goes away mid-upload and a brand-new session
  // (fresh cookie jar, same account) resumes. Nothing lives client-side.
  const resumed = new Client(origin);
  await resumed.login(account.credentials, account.label);
  account.client = resumed;

  const repeats = await Promise.all(
    Array.from({ length: 5 }, () => putChunk(resumed, id, 1, chunkAt(bytes, 1), total)),
  );
  assert.deepEqual(repeats.map((r) => r.status), [204, 204, 204, 204, 204], "concurrent identical chunk 1");

  expectStatus(await putChunk(resumed, id, 2, chunkAt(bytes, 2), total), 204, "chunk 2 after resume");

  const completes = await Promise.all(Array.from({ length: 5 }, () => complete(resumed, id)));
  for (const result of completes) {
    expectStatus(result, 200, "concurrent complete");
    assert.equal(result.json.data.imported, 1, "concurrent complete imported count");
    assert.deepEqual(result.json.data, completes[0].json.data, "concurrent completes agree");
  }
  assert.equal(await memberCount(resumed, member), 1, "member persisted exactly once");

  const replay = expectStatus(await complete(resumed, id), 200, "complete replay");
  assert.equal(replay.json.data.imported, 1, "complete replay imported count");
  expectStatus(await putChunk(resumed, id, 0, chunkAt(bytes, 0), total), 204, "chunk replay after completion");
  expectStatus(await complete(resumed, id), 200, "complete after chunk replay");
  assert.equal(await memberCount(resumed, member), 1, "replays did not re-import");

  console.log("PASS interruption/resume: partial state survives a new session; early complete 409");
  console.log("PASS repetition: identical replays 204, conflicting replays 409, complete replays idempotent");
  console.log("PASS concurrency: 5x identical chunk and 5x complete raced, payload imported exactly once");
  return { id, member };
}

function loadPg() {
  const candidates = [];
  if (process.env.IMPORT_RESUME_PG_MODULE) candidates.push(process.env.IMPORT_RESUME_PG_MODULE);
  candidates.push("pg");
  let lastError;
  for (const candidate of candidates) {
    try {
      const resolved = require.resolve(candidate);
      return require(resolved);
    } catch (error) {
      try { return require(candidate); } catch (inner) { lastError = inner; }
    }
  }
  throw new Error(
    `SOLARA_TEST_DATABASE_URL is set but no pg driver is resolvable (${lastError.message}); ` +
    "set IMPORT_RESUME_PG_MODULE or NODE_PATH to an install containing pg",
  );
}

async function scenarioExpiration(account, resumedUpload) {
  const connectionString = process.env.SOLARA_TEST_DATABASE_URL;
  if (!connectionString) {
    console.log("SKIP expiration: SOLARA_TEST_DATABASE_URL unset (1 h / 24 h cannot be waited out)");
    return false;
  }
  const url = new URL(connectionString);
  assert.ok(["127.0.0.1", "localhost", "::1"].includes(url.hostname), "refusing non-loopback test database");
  assert.match(url.pathname, /test|qa|synthetic/i, `refusing database ${url.pathname}; name must mark it disposable`);

  const { Client: PgClient } = loadPg();
  const pg = new PgClient({ connectionString });
  await pg.connect();
  try {
    const expire = async (uploadId) => {
      const result = await pg.query(
        "UPDATE import_uploads SET expires_at = now() - interval '1 minute' WHERE upload_id = $1",
        [uploadId],
      );
      assert.equal(result.rowCount, 1, `expire ${uploadId}: rowCount ${result.rowCount}`);
    };

    // An abandoned upload expires: its next chunk conflicts and completion
    // is gone (404). Re-opening the same id at chunk 0 starts cleanly,
    // because the chunk-0 path deletes expired rows for the owner first.
    const total = CHUNK + 999;
    const member = `Synthetic expiring ${randomUUID()}`;
    const bytes = bundleWithMember(member, total);
    const abandoned = randomUUID();
    expectStatus(await putChunk(account.client, abandoned, 0, chunkAt(bytes, 0), total), 204, "expiring chunk 0");
    await expire(abandoned);
    expectStatus(await putChunk(account.client, abandoned, 1, chunkAt(bytes, 1), total), 409, "chunk after expiry");
    expectStatus(await complete(account.client, abandoned), 404, "complete after expiry");
    expectStatus(await putChunk(account.client, abandoned, 0, chunkAt(bytes, 0), total), 204, "re-open expired id");
    expectStatus(await putChunk(account.client, abandoned, 1, chunkAt(bytes, 1), total), 204, "chunk 1 after re-open");
    expectStatus(await complete(account.client, abandoned), 200, "complete after re-open");
    assert.equal(await memberCount(account.client, member), 1, "re-opened upload imported once");

    // A completed receipt expires after its retention window: replaying
    // complete is 404 (not a silent re-import) and late chunks conflict.
    await expire(resumedUpload.id);
    expectStatus(await complete(account.client, resumedUpload.id), 404, "complete replay after receipt expiry");
    console.log("PASS expiration: abandoned upload 409/404, clean re-open, expired receipt 404 without re-import");
    return true;
  } finally {
    await pg.end();
  }
}

async function scenarioIsolation(accountA, accountB) {
  const memberA = `Synthetic isolation A ${randomUUID()}`;
  const total = CHUNK + 999;
  const bytes = bundleWithMember(memberA, total);
  const id = randomUUID();

  expectStatus(await putChunk(accountA.client, id, 0, chunkAt(bytes, 0), total), 204, "A chunk 0");
  // B has no such upload: nothing to append to and nothing to complete.
  expectStatus(await putChunk(accountB.client, id, 1, chunkAt(bytes, 1), total), 409, "B chunk 1 on A's id");
  expectStatus(await complete(accountB.client, id), 404, "B complete on A's id");
  assert.equal(await memberCount(accountB.client, memberA), 0, "B cannot see A's member before import");

  expectStatus(await putChunk(accountA.client, id, 1, chunkAt(bytes, 1), total), 204, "A chunk 1");
  const done = expectStatus(await complete(accountA.client, id), 200, "A complete");
  assert.equal(done.json.data.imported, 1, "A imported count");
  assert.equal(await memberCount(accountA.client, memberA), 1, "A sees its member");
  assert.equal(await memberCount(accountB.client, memberA), 0, "B still cannot see A's member");

  const memberB = `Synthetic isolation B ${randomUUID()}`;
  const own = Buffer.from(JSON.stringify({ members: [{ name: memberB }] }));
  const ownId = randomUUID();
  expectStatus(await putChunk(accountB.client, ownId, 0, own, own.length), 204, "B own chunk 0");
  expectStatus(await complete(accountB.client, ownId), 200, "B own complete");
  assert.equal(await memberCount(accountB.client, memberB), 1, "B sees its own member");
  assert.equal(await memberCount(accountA.client, memberB), 0, "A cannot see B's member");
  console.log("PASS isolation: second account gets 409/404 on the first account's upload and disjoint exports");
  return { rows: 1 };
}

async function scenarioQuotas(accountB, tracked) {
  const empty = Buffer.from(JSON.stringify({ members: [] }));
  let rows = tracked.rows;

  // Six racing opens for one owner: the per-owner advisory lock serializes
  // the quota check, so exactly the two incomplete slots are admitted.
  const racers = Array.from({ length: 6 }, () => ({ id: randomUUID(), promise: null }));
  for (const racer of racers) racer.promise = putChunk(accountB.client, racer.id, 0, empty, empty.length);
  const results = await Promise.all(racers.map((r) => r.promise));
  const statuses = results.map((r) => r.status).sort((a, b) => a - b);
  assert.deepEqual(statuses, [204, 204, 409, 409, 409, 409], `racing opens: ${statuses}`);
  const winners = racers.filter((_, i) => results[i].status === 204).map((r) => r.id);
  rows += winners.length;

  expectStatus(await putChunk(accountB.client, randomUUID(), 0, empty, empty.length), 409, "third incomplete upload");

  expectStatus(await complete(accountB.client, winners[0]), 200, "complete a winner frees a slot");
  const freed = randomUUID();
  expectStatus(await putChunk(accountB.client, freed, 0, empty, empty.length), 204, "open after slot freed");
  expectStatus(await complete(accountB.client, freed), 200, "complete the freed-slot upload");
  rows += 1;
  expectStatus(await complete(accountB.client, winners[1]), 200, "complete the other winner");
  console.log("PASS quota (incomplete): racing opens admit exactly 2, third is 409, completing frees a slot");

  // Total-rows cap: with zero incomplete uploads left, the 65th row for the
  // owner is still refused, while existing receipts keep answering.
  while (rows < 64) {
    const id = randomUUID();
    expectStatus(await putChunk(accountB.client, id, 0, empty, empty.length), 204, `fill upload ${rows + 1}`);
    expectStatus(await complete(accountB.client, id), 200, `fill complete ${rows + 1}`);
    rows += 1;
  }
  assert.equal(rows, 64);
  expectStatus(await putChunk(accountB.client, randomUUID(), 0, empty, empty.length), 409, "65th upload row");
  const receiptReplay = expectStatus(await complete(accountB.client, winners[0]), 200, "receipt replay at the cap");
  assert.equal(receiptReplay.json.data.imported, 0, "receipt replay stays the stored summary");
  console.log("PASS quota (total): 65th row is 409 with nothing incomplete; stored receipts still replay");
}

async function main() {
  const origin = originUrl();
  const accountA = syntheticAccount("A");
  const accountB = syntheticAccount("B");
  accountA.client = new Client(origin);
  accountB.client = new Client(origin);
  await accountA.client.registerAndLogin(accountA.credentials, "A");
  await accountB.client.registerAndLogin(accountB.credentials, "B");

  await scenarioValidation(accountA.client);
  const resumed = await scenarioResume(origin, accountA);
  const expirationCovered = await scenarioExpiration(accountA, resumed);
  const trackedB = await scenarioIsolation(accountA, accountB);
  await scenarioQuotas(accountB, trackedB);

  assert.equal(await memberCount(accountB.client, resumed.member), 0, "B never sees A's resumed member");
  console.log(
    `PASS ${origin}: interruption/resume, repetition, concurrency, quotas, isolation` +
    (expirationCovered ? ", expiration" : "; expiration SKIPPED"),
  );
}

main().catch((error) => {
  console.error(`FAIL: ${error.message}`);
  process.exitCode = 1;
});
