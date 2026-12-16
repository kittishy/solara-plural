import {
  CONTINUITY_KINDS,
  CONTINUITY_LIMITS,
  type ContinuityCreateFields,
  type ContinuityKind,
  type ContinuityPatch,
  type ContinuityPatchFields,
} from './types';

export { CONTINUITY_KINDS, CONTINUITY_LIMITS };
export type { ContinuityCreateFields, ContinuityKind, ContinuityPatch, ContinuityPatchFields };

type ValidationResult<T> =
  | { ok: true; value: T }
  | { ok: false; error: string };

const FORBIDDEN_EXTRA_KEYS = new Set(['__proto__', 'constructor', 'prototype']);
const DATE_ONLY = /^(\d{4})-(\d{2})-(\d{2})$/;
const DATE_TIME =
  /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2})(?:\.(\d{1,9}))?)?(Z|[+-]\d{2}:\d{2})?$/;

function fail<T = never>(error: string): ValidationResult<T> {
  return { ok: false, error };
}

function succeed<T>(value: T): ValidationResult<T> {
  return { ok: true, value };
}

function hasOwn(record: Record<string, unknown>, key: string): boolean {
  return Object.prototype.hasOwnProperty.call(record, key);
}

export function isPlainObject(value: unknown): value is Record<string, unknown> {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return false;
  const prototype = Object.getPrototypeOf(value);
  return prototype === Object.prototype || prototype === null;
}

function isValidCalendarDate(year: number, month: number, day: number): boolean {
  if (month < 1 || month > 12 || day < 1 || day > 31) return false;
  const date = new Date(Date.UTC(2000, month - 1, day));
  date.setUTCFullYear(year);
  return (
    date.getUTCFullYear() === year
    && date.getUTCMonth() === month - 1
    && date.getUTCDate() === day
  );
}

/**
 * Accepts a calendar date or an ISO-8601 date-time with optional seconds,
 * fractional seconds, and timezone. Deliberately strict: continuity dates are
 * shown as-is, so a value that Date.parse() would guess at must not slip in.
 */
export function isValidIsoDate(value: string): boolean {
  if (!value || value.length > CONTINUITY_LIMITS.dateMax) return false;

  const dateOnly = DATE_ONLY.exec(value);
  if (dateOnly) {
    return isValidCalendarDate(Number(dateOnly[1]), Number(dateOnly[2]), Number(dateOnly[3]));
  }

  const dateTime = DATE_TIME.exec(value);
  if (!dateTime) return false;
  if (!isValidCalendarDate(Number(dateTime[1]), Number(dateTime[2]), Number(dateTime[3]))) {
    return false;
  }

  const hour = Number(dateTime[4]);
  const minute = Number(dateTime[5]);
  const second = dateTime[6] === undefined ? 0 : Number(dateTime[6]);
  if (hour > 23 || minute > 59 || second > 59) return false;

  const offset = dateTime[8];
  if (offset && offset !== 'Z') {
    const offsetHour = Number(offset.slice(1, 3));
    const offsetMinute = Number(offset.slice(4, 6));
    if (offsetHour > 14 || offsetMinute > 59) return false;
    if (offsetHour === 14 && offsetMinute !== 0) return false;
  }

  return true;
}

function sanitizeExtraValue(
  value: unknown,
  depth: number,
): ValidationResult<unknown> {
  if (value === null || typeof value === 'boolean') return succeed(value);

  if (typeof value === 'string') {
    if (value.length > CONTINUITY_LIMITS.extraStringMax) {
      return fail(`extra strings must be at most ${CONTINUITY_LIMITS.extraStringMax} characters`);
    }
    return succeed(value);
  }

  if (typeof value === 'number') {
    if (!Number.isFinite(value)) return fail('extra numbers must be finite');
    return succeed(value);
  }

  if (Array.isArray(value)) {
    if (depth > CONTINUITY_LIMITS.extraDepthMax) {
      return fail('extra is nested too deeply');
    }
    if (value.length > CONTINUITY_LIMITS.extraArrayMax) {
      return fail(`extra arrays must have at most ${CONTINUITY_LIMITS.extraArrayMax} items`);
    }
    const items: unknown[] = [];
    for (const item of value) {
      const sanitized = sanitizeExtraValue(item, depth + 1);
      if (!sanitized.ok) return sanitized;
      items.push(sanitized.value);
    }
    return succeed(items);
  }

  if (isPlainObject(value)) {
    if (depth > CONTINUITY_LIMITS.extraDepthMax) {
      return fail('extra is nested too deeply');
    }
    const keys = Object.keys(value);
    if (keys.length > CONTINUITY_LIMITS.extraKeysMax) {
      return fail(`extra objects must have at most ${CONTINUITY_LIMITS.extraKeysMax} keys`);
    }
    const sanitized: Record<string, unknown> = {};
    for (const key of keys) {
      if (FORBIDDEN_EXTRA_KEYS.has(key)) {
        return fail(`extra contains a forbidden key: ${key}`);
      }
      const child = sanitizeExtraValue(value[key], depth + 1);
      if (!child.ok) return child;
      sanitized[key] = child.value;
    }
    return succeed(sanitized);
  }

  return fail('extra must contain only plain JSON data');
}

export function normalizeExtra(value: unknown): ValidationResult<Record<string, unknown>> {
  if (value === undefined || value === null) return succeed({});
  if (!isPlainObject(value)) return fail('extra must be a plain object');

  const sanitized = sanitizeExtraValue(value, 0);
  if (!sanitized.ok) return sanitized;
  if (!isPlainObject(sanitized.value)) return fail('extra must be a plain object');

  let serialized: string;
  try {
    serialized = JSON.stringify(sanitized.value);
  } catch {
    return fail('extra must be JSON-serializable');
  }
  if (serialized.length > CONTINUITY_LIMITS.extraJsonMax) {
    return fail(`extra is too large (max ${CONTINUITY_LIMITS.extraJsonMax} characters)`);
  }

  return succeed(sanitized.value);
}

function normalizeKind(value: unknown): ValidationResult<ContinuityKind> {
  if (typeof value !== 'string' || !(CONTINUITY_KINDS as readonly string[]).includes(value)) {
    return fail('Invalid kind');
  }
  return succeed(value as ContinuityKind);
}

function normalizeTitle(value: unknown): ValidationResult<string> {
  if (typeof value !== 'string') return fail('Title is required');
  const title = value.trim();
  if (!title) return fail('Title is required');
  if (title.length > CONTINUITY_LIMITS.titleMax) {
    return fail(`Title is too long (max ${CONTINUITY_LIMITS.titleMax} characters)`);
  }
  return succeed(title);
}

function normalizeBody(value: unknown): ValidationResult<string> {
  if (value === undefined || value === null) return succeed('');
  if (typeof value !== 'string') return fail('Body must be a string');
  const body = value.trim();
  if (body.length > CONTINUITY_LIMITS.bodyMax) {
    return fail(`Body is too long (max ${CONTINUITY_LIMITS.bodyMax} characters)`);
  }
  return succeed(body);
}

function normalizeMemberId(value: unknown): ValidationResult<string | null> {
  if (value === undefined || value === null) return succeed(null);
  if (typeof value !== 'string') return fail('memberId must be a string or null');
  const memberId = value.trim();
  if (memberId.length > CONTINUITY_LIMITS.idMax) {
    return fail(`memberId is too long (max ${CONTINUITY_LIMITS.idMax} characters)`);
  }
  return succeed(memberId || null);
}

function normalizeDate(value: unknown): ValidationResult<string | null> {
  if (value === undefined || value === null) return succeed(null);
  if (typeof value !== 'string') return fail('date must be a valid ISO date/time');
  const date = value.trim();
  if (!date) return succeed(null);
  if (!isValidIsoDate(date)) return fail('date must be a valid ISO date/time');
  return succeed(date);
}

export function validateContinuityCreate(
  input: Record<string, unknown>,
): ValidationResult<ContinuityCreateFields> {
  const kind = normalizeKind(input.kind);
  if (!kind.ok) return kind;

  const title = normalizeTitle(input.title);
  if (!title.ok) return title;

  const body = normalizeBody(input.body);
  if (!body.ok) return body;

  const memberId = normalizeMemberId(input.memberId);
  if (!memberId.ok) return memberId;

  const date = normalizeDate(input.date);
  if (!date.ok) return date;

  const extra = normalizeExtra(input.extra);
  if (!extra.ok) return extra;

  return succeed({
    kind: kind.value,
    title: title.value,
    body: body.value,
    memberId: memberId.value,
    date: date.value,
    extra: extra.value,
  });
}

export function validateContinuityId(value: unknown): ValidationResult<string> {
  if (typeof value !== 'string') return fail('id is required');
  const id = value.trim();
  if (!id) return fail('id is required');
  if (id.length > CONTINUITY_LIMITS.idMax) {
    return fail(`id is too long (max ${CONTINUITY_LIMITS.idMax} characters)`);
  }
  return succeed(id);
}

export function validateContinuityPatch(
  input: Record<string, unknown>,
): ValidationResult<ContinuityPatch> {
  const id = validateContinuityId(input.id);
  if (!id.ok) return id;

  const fields: ContinuityPatchFields = {};

  if (hasOwn(input, 'kind')) {
    const kind = normalizeKind(input.kind);
    if (!kind.ok) return kind;
    fields.kind = kind.value;
  }

  if (hasOwn(input, 'title')) {
    const title = normalizeTitle(input.title);
    if (!title.ok) return title;
    fields.title = title.value;
  }

  if (hasOwn(input, 'body')) {
    const body = normalizeBody(input.body);
    if (!body.ok) return body;
    fields.body = body.value;
  }

  if (hasOwn(input, 'memberId')) {
    const memberId = normalizeMemberId(input.memberId);
    if (!memberId.ok) return memberId;
    fields.memberId = memberId.value;
  }

  if (hasOwn(input, 'date')) {
    const date = normalizeDate(input.date);
    if (!date.ok) return date;
    fields.date = date.value;
  }

  if (hasOwn(input, 'extra')) {
    const extra = normalizeExtra(input.extra);
    if (!extra.ok) return extra;
    fields.extra = extra.value;
  }

  if (Object.keys(fields).length === 0) return fail('No fields to update');

  return succeed({ id: id.value, fields });
}
