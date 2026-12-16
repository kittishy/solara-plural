/**
 * Shared date formatting and validation for the Continuidade feature.
 * Pure functions, no side effects, pt-BR locale.
 */

const PT_MONTHS_SHORT = [
  "jan",
  "fev",
  "mar",
  "abr",
  "mai",
  "jun",
  "jul",
  "ago",
  "set",
  "out",
  "nov",
  "dez",
];

const PT_MONTHS_LONG = [
  "janeiro",
  "fevereiro",
  "março",
  "abril",
  "maio",
  "junho",
  "julho",
  "agosto",
  "setembro",
  "outubro",
  "novembro",
  "dezembro",
];

/**
 * Checks if a string is a valid ISO date (YYYY-MM-DD) representing a real calendar date.
 */
export function isIsoDate(value: string): boolean {
  if (typeof value !== "string" || value.length !== 10) return false;
  if (value[4] !== "-" || value[7] !== "-") return false;

  const year = Number(value.slice(0, 4));
  const month = Number(value.slice(5, 7));
  const day = Number(value.slice(8, 10));

  if (
    !Number.isInteger(year) ||
    !Number.isInteger(month) ||
    !Number.isInteger(day)
  )
    return false;
  if (month < 1 || month > 12) return false;
  if (day < 1 || day > 31) return false;

  const date = new Date(Date.UTC(year, month - 1, day));
  return (
    date.getUTCFullYear() === year &&
    date.getUTCMonth() === month - 1 &&
    date.getUTCDate() === day
  );
}

/**
 * Returns the ISO date string if valid, otherwise null.
 * Trims whitespace before validation.
 */
export function normalizeIsoDate(
  value: string | null | undefined,
): string | null {
  if (value == null) return null;
  const trimmed = value.trim();
  return isIsoDate(trimmed) ? trimmed : null;
}

/**
 * Formats an ISO date as "DD MMM" in pt-BR (e.g., "12 mar").
 * Returns null for invalid or null dates.
 */
export function formatShortDate(value: string | null): string | null {
  const norm = normalizeIsoDate(value);
  if (!norm) return null;
  const day = Number(norm.slice(8, 10));
  const month = Number(norm.slice(5, 7)) - 1;
  return `${day} ${PT_MONTHS_SHORT[month]}`;
}

/**
 * Formats an ISO date as "DD de MMMM de YYYY" in pt-BR (e.g., "12 de março de 2026").
 * Returns null for invalid or null dates.
 */
export function formatLongDate(value: string | null): string | null {
  const norm = normalizeIsoDate(value);
  if (!norm) return null;
  const day = Number(norm.slice(8, 10));
  const month = Number(norm.slice(5, 7)) - 1;
  const year = norm.slice(0, 4);
  return `${day} de ${PT_MONTHS_LONG[month]} de ${year}`;
}

/**
 * Returns a friendly day label relative to a reference date (both ISO strings).
 * "Hoje", "Amanhã", "Ontem", or short date for other days.
 * If the reference date is invalid, falls back to short date of the target.
 */
export function dayLabel(target: string, reference: string): string {
  const ref = normalizeIsoDate(reference);
  const tgt = normalizeIsoDate(target);
  if (!tgt) return "";
  if (!ref) return formatShortDate(tgt) ?? "";

  if (tgt === ref) return "Hoje";

  const [refY, refM, refD] = ref.split("-").map(Number);
  const [tgtY, tgtM, tgtD] = tgt.split("-").map(Number);

  const refDate = new Date(Date.UTC(refY, refM - 1, refD));
  const tgtDate = new Date(Date.UTC(tgtY, tgtM - 1, tgtD));

  const diff = Math.round((tgtDate.getTime() - refDate.getTime()) / 86400000);

  if (diff === 1) return "Amanhã";
  if (diff === -1) return "Ontem";

  return formatShortDate(tgt) ?? "";
}

/**
 * Returns today's date as ISO string (YYYY-MM-DD) from a Date object,
 * using local calendar parts to avoid timezone drift.
 */
export function todayIso(date: Date = new Date()): string {
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}
