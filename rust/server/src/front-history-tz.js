"use strict";

// Retroactive front-history times in the browser's local timezone (TS
// parity): the SSR history forms render/submit datetime-local values, and
// the server takes naive values as UTC. TS instead treats the input as
// device-local wall time (`new Date(value)` / `toDatetimeLocalValue`), so
// the same typed wall time is a different instant outside UTC. This script
// converts only the displayed/submitted strings: on load UTC wall ->
// local wall (what the user sees and edits), on submit local wall -> UTC
// wall (what the server stores). An untouched value round-trips exactly,
// so the server's unchanged-value preservation (exact stored instant,
// seconds included) still applies. Without JavaScript the forms keep the
// server's UTC behaviour (documented SSR deviation).
//
// The same script formats stored-instant labels (`[data-utc-instant]`,
// e.g. the front page "since HH:MM" and the history list) in the browser's
// local timezone via Intl, matching the TS `toLocaleString` rendering; the
// server-rendered UTC text remains the no-JavaScript fallback.

function parseWall(value) {
  const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2}))?$/.exec(value || "");
  if (!match) return null;
  const [, y, mo, d, h, mi, s] = match.map((part, i) => (i === 0 ? part : Number(part)));
  if (mo < 1 || mo > 12 || d < 1 || d > 31 || h > 23 || mi > 59 || (s || 0) > 59) return null;
  return { y, mo, d, h, mi, s: s || 0, hasSeconds: match[6] !== undefined };
}

function formatWall(date, utc, hasSeconds) {
  const get = utc ? "getUTC" : "get";
  const pad = (n) => String(n).padStart(2, "0");
  const base =
    `${date[get + "FullYear"]()}-${pad(date[get + "Month"]() + 1)}-${pad(date[get + "Date"]())}` +
    `T${pad(date[get + "Hours"]())}:${pad(date[get + "Minutes"]())}`;
  return hasSeconds ? `${base}:${pad(date[get + "Seconds"]())}` : base;
}

// Server-rendered UTC wall value -> browser-local wall value.
function utcWallToLocalWall(value) {
  const p = parseWall(value);
  if (!p) return null;
  return formatWall(new Date(Date.UTC(p.y, p.mo - 1, p.d, p.h, p.mi, p.s)), false, p.hasSeconds);
}

// Browser-local wall value -> UTC wall value for the server.
function localWallToUtcWall(value) {
  const p = parseWall(value);
  if (!p) return null;
  return formatWall(new Date(p.y, p.mo - 1, p.d, p.h, p.mi, p.s), true, p.hasSeconds);
}

// Format a stored ISO instant for display: "time" -> HH:MM, anything else
// -> day/month/year + time, both in the given locale (page language) and
// the browser's timezone. Null for unparseable input.
function formatInstant(iso, format, lang) {
  const date = new Date(iso || "");
  if (Number.isNaN(date.getTime())) return null;
  const options =
    format === "time"
      ? { hour: "2-digit", minute: "2-digit", hour12: false }
      : { day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit" };
  try {
    return new Intl.DateTimeFormat(lang || undefined, options).format(date);
  } catch {
    return null;
  }
}

if (typeof module !== "undefined") {
  module.exports = { parseWall, utcWallToLocalWall, localWallToUtcWall, formatInstant };
}

if (typeof document !== "undefined") {
  const convert = (input, fn) => {
    if (!input.value) return;
    const converted = fn(input.value);
    if (converted) input.value = converted;
  };
  const inputs = document.querySelectorAll('input[type="datetime-local"]');
  inputs.forEach((input) => convert(input, utcWallToLocalWall));
  const forms = new Set([...inputs].map((input) => input.form).filter(Boolean));
  forms.forEach((form) => {
    form.addEventListener("submit", () => {
      form.querySelectorAll('input[type="datetime-local"]').forEach((input) =>
        convert(input, localWallToUtcWall),
      );
    });
  });
  // Stored-instant labels: "time" keeps any localized prefix (e.g.
  // "desde HH:MM") and swaps only the trailing clock time.
  const lang = document.documentElement.lang || undefined;
  document.querySelectorAll("[data-utc-instant]").forEach((el) => {
    const format = el.getAttribute("data-instant-format") || "datetime";
    const formatted = formatInstant(el.getAttribute("data-utc-instant"), format, lang);
    if (!formatted) return;
    el.textContent =
      format === "time"
        ? el.textContent.replace(/\d{2}:\d{2}(?::\d{2})?$/, formatted)
        : formatted;
  });
}
