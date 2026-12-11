const { test } = require("node:test");
const assert = require("node:assert/strict");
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
  const offsetMs = -new Date(Date.UTC(2026, 0, 2, 12, 30)).getTimezoneOffset() * 60000;
  assert.equal(asUtc - original, offsetMs);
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
