const { test } = require("node:test");
const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const path = require("node:path");
const { parseWall, utcWallToLocalWall, localWallToUtcWall, formatInstant } = require("../server/src/front-history-tz.js");

// Round-trip properties are timezone-independent: converting a UTC wall
// value to local wall and back (and vice versa) must be the identity, and
// in a non-UTC zone the intermediate wall value must move by the offset
// (checked via Date itself, not a hardcoded offset).
const SAMPLES = ["2026-01-02T09:30", "2026-01-02T12:30", "2026-01-03T00:30", "2026-01-02T03:04:05"];

test("utc->local->utc and local->utc->local round-trip exactly", () => {
  for (const value of SAMPLES) {
    assert.equal(localWallToUtcWall(utcWallToLocalWall(value)), value, `utc round-trip ${value}`);
    assert.equal(utcWallToLocalWall(localWallToUtcWall(value)), value, `local round-trip ${value}`);
  }
});

test("conversion moves the wall time by the zone offset (Date-derived)", () => {
  const value = "2026-01-02T12:30";
  const local = utcWallToLocalWall(value);
  const [y, mo, d, h, mi] = local.split(/[-T:]/).map(Number);
  const asUtc = Date.UTC(y, mo - 1, d, h, mi);
  const original = Date.UTC(2026, 0, 2, 12, 30);
  // Difference is exactly the local offset at that instant (0 in UTC zones).
  // Normalize -0 to +0: in UTC, -getTimezoneOffset() is -0, and
  // assert/strict (Object.is) distinguishes -0 from the +0 difference.
  const rawOffsetMs = -new Date(Date.UTC(2026, 0, 2, 12, 30)).getTimezoneOffset() * 60000;
  const offsetMs = rawOffsetMs === 0 ? 0 : rawOffsetMs;
  assert.equal(asUtc - original, offsetMs);
});

test("conversion is proven in UTC and in non-UTC zones (TZ env, child process)", () => {
  // The in-process test above only proves a non-zero move when the runner
  // itself is non-UTC (CI runs in UTC, where identity is the correct but
  // vacuous expectation). Spawn fresh processes with TZ set at startup so
  // both the UTC identity and moves in each offset direction are proven
  // regardless of the runner's zone. The child also reports its resolved
  // zone, so a runner that ignored TZ fails loudly instead of passing on
  // the wrong zone.
  const modulePath = JSON.stringify(
    path.join(__dirname, "..", "server", "src", "front-history-tz.js"),
  );
  const script = `
    const { utcWallToLocalWall } = require(${modulePath});
    const value = "2026-01-02T12:30";
    const local = utcWallToLocalWall(value);
    const [y, mo, d, h, mi] = local.split(/[-T:]/).map(Number);
    const norm = (n) => (n === 0 ? 0 : n);
    const diffMs = norm(Date.UTC(y, mo - 1, d, h, mi) - Date.UTC(2026, 0, 2, 12, 30));
    const offsetMs = norm(-new Date(Date.UTC(2026, 0, 2, 12, 30)).getTimezoneOffset() * 60000);
    process.stdout.write(JSON.stringify({
      timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone,
      local,
      diffMs,
      offsetMs,
    }));
  `;
  const cases = [
    { tz: "UTC", local: "2026-01-02T12:30", offsetMs: 0 },
    { tz: "America/Sao_Paulo", local: "2026-01-02T09:30", offsetMs: -3 * 3600000 },
    { tz: "Asia/Tokyo", local: "2026-01-02T21:30", offsetMs: 9 * 3600000 },
  ];
  for (const expected of cases) {
    const child = spawnSync(process.execPath, ["-e", script], {
      encoding: "utf8",
      env: { ...process.env, TZ: expected.tz },
    });
    assert.equal(child.status, 0, `${expected.tz} child: ${child.stderr || child.error || ""}`);
    const actual = JSON.parse(child.stdout);
    assert.equal(actual.timeZone, expected.tz, `${expected.tz} resolved zone`);
    assert.equal(actual.local, expected.local, `${expected.tz} local wall`);
    assert.equal(actual.diffMs, expected.offsetMs, `${expected.tz} wall move`);
    assert.equal(actual.offsetMs, expected.offsetMs, `${expected.tz} Date-derived offset`);
    assert.equal(actual.diffMs, actual.offsetMs, `${expected.tz} move matches offset`);
  }
});

test("formatInstant formats time/datetime in the requested locale and zone", () => {
  const iso = "2026-01-02T12:30:45.000Z";
  const expectedTime = new Intl.DateTimeFormat("pt-BR", {
    hour: "2-digit", minute: "2-digit", hour12: false,
  }).format(new Date(iso));
  assert.equal(formatInstant(iso, "time", "pt-BR"), expectedTime);
  const expectedDateTime = new Intl.DateTimeFormat("pt-BR", {
    day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit",
  }).format(new Date(iso));
  assert.equal(formatInstant(iso, "datetime", "pt-BR"), expectedDateTime);
  assert.equal(formatInstant(iso, "anything", "en"), formatInstant(iso, "datetime", "en"));
  assert.equal(formatInstant("not-a-date", "time", "pt-BR"), null);
  assert.equal(formatInstant("", "datetime", "pt-BR"), null);
});

test("invalid wall values are rejected, empty stays empty upstream", () => {
  assert.equal(parseWall("2026-13-02T09:30"), null);
  assert.equal(parseWall("2026-01-02T24:30"), null);
  assert.equal(parseWall("not-a-date"), null);
  assert.equal(parseWall(""), null);
  assert.equal(utcWallToLocalWall("2026-01-02"), null);
  assert.deepEqual(parseWall("2026-01-02T09:30"), {
    y: 2026, mo: 1, d: 2, h: 9, mi: 30, s: 0, hasSeconds: false,
  });
});
