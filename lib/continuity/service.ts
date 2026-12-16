import { todayCopy } from '@/components/continuity/today-i18n';
import { isLanguage } from '@/lib/i18n';
import { createHash } from 'node:crypto';
import { and, eq, gte, lt, inArray } from 'drizzle-orm';
import { createId } from '@paralleldrive/cuid2';
import { db } from '@/lib/db';
import { continuityRecords } from '@/lib/db/schema';
import { resolveOptionalOwnedMemberId } from '@/lib/api/member-ownership';
import {
  isPlainObject,
  validateContinuityCreate,
  validateContinuityId,
  validateContinuityPatch,
} from './validate';
import { CONTINUITY_KINDS, type ContinuityRecordItem } from './types';

type ContinuityRow = typeof continuityRecords.$inferSelect;

export type ContinuityServiceResult<T> =
  | { ok: true; value: T }
  | { ok: false; error: string; status: number };

// Internal settings such as push privacy are deliberately outside the public
// record kinds. Apply the same boundary on reads, updates and deletions.
function editableBy(systemId: string) {
  return and(
    eq(continuityRecords.systemId, systemId),
    inArray(continuityRecords.kind, [...CONTINUITY_KINDS]),
  );
}

function parseStoredExtra(raw: unknown): Record<string, unknown> {
  if (typeof raw !== 'string' || !raw.trim()) return {};
  try {
    const parsed: unknown = JSON.parse(raw);
    return isPlainObject(parsed) ? parsed : {};
  } catch {
    return {};
  }
}

function toIsoString(value: Date | string): string {
  return value instanceof Date ? value.toISOString() : new Date(value).toISOString();
}

function mapContinuityRow(row: ContinuityRow): ContinuityRecordItem {
  return {
    id: row.id,
    kind: row.kind as ContinuityRecordItem['kind'],
    title: row.title,
    body: row.body ?? '',
    memberId: row.memberId ?? null,
    date: row.date ?? null,
    extra: parseStoredExtra(row.extra),
    createdAt: toIsoString(row.createdAt),
    updatedAt: toIsoString(row.updatedAt),
  };
}

export async function listContinuityRecords(
  systemId: string,
): Promise<ContinuityServiceResult<ContinuityRecordItem[]>> {
  const rows = await db.query.continuityRecords.findMany({
    where: editableBy(systemId),
    orderBy: (record, { desc }) => [desc(record.createdAt)],
  });

  return { ok: true, value: rows.map(mapContinuityRow) };
}

export async function createContinuityRecord(
  systemId: string,
  input: Record<string, unknown>,
): Promise<ContinuityServiceResult<ContinuityRecordItem>> {
  const validated = validateContinuityCreate(input);
  if (!validated.ok) return { ok: false, error: validated.error, status: 400 };

  const fields = validated.value;
  const member = await resolveOptionalOwnedMemberId(systemId, fields.memberId);
  if (!member.ok) return { ok: false, error: member.error, status: 400 };

  const now = new Date();
  const [row] = await db
    .insert(continuityRecords)
    .values({
      id: createId(),
      systemId,
      memberId: member.memberId,
      kind: fields.kind,
      title: fields.title,
      body: fields.body,
      date: fields.date,
      extra: JSON.stringify(fields.extra),
      createdAt: now,
      updatedAt: now,
    })
    .returning();

  if (!row) {
    return { ok: false, error: 'Failed to create continuity record', status: 500 };
  }

  return { ok: true, value: mapContinuityRow(row) };
}

export async function updateContinuityRecord(
  systemId: string,
  input: Record<string, unknown>,
): Promise<ContinuityServiceResult<ContinuityRecordItem>> {
  const validated = validateContinuityPatch(input);
  if (!validated.ok) return { ok: false, error: validated.error, status: 400 };

  const { id, fields } = validated.value;
  const version = input.expectedUpdatedAt;
  const expected = typeof version === 'string' ? new Date(version) : null;
  if (version !== undefined && (!expected || !Number.isFinite(expected.getTime()) || expected.toISOString() !== version)) {
    return { ok: false, error: 'Invalid expectedUpdatedAt', status: 400 };
  }
  // PostgreSQL may keep microseconds that our ISO/JS representation omits.
  // Match the entire represented millisecond and always advance past it.
  const next = expected ? new Date(expected.getTime() + 1) : null;
  const updates: Partial<typeof continuityRecords.$inferInsert> = {
    updatedAt: new Date(Math.max(Date.now(), next?.getTime() ?? 0)),
  };

  if (fields.kind !== undefined) updates.kind = fields.kind;
  if (fields.title !== undefined) updates.title = fields.title;
  if (fields.body !== undefined) updates.body = fields.body;
  if (fields.extra !== undefined) updates.extra = JSON.stringify(fields.extra);

  if ('date' in fields) updates.date = fields.date ?? null;

  if ('memberId' in fields) {
    const member = await resolveOptionalOwnedMemberId(systemId, fields.memberId);
    if (!member.ok) return { ok: false, error: member.error, status: 400 };
    updates.memberId = member.memberId;
  }

  const rows = await db
    .update(continuityRecords)
    .set(updates)
    .where(and(
      eq(continuityRecords.id, id),
      editableBy(systemId),
      expected && next ? and(gte(continuityRecords.updatedAt, expected), lt(continuityRecords.updatedAt, next)) : undefined,
    ))
    .returning();

  const row = rows[0];
  if (!row && expected) return { ok: false, error: 'Record changed', status: 409 };
  if (!row) return { ok: false, error: 'Record not found', status: 404 };

  return { ok: true, value: mapContinuityRow(row) };
}

export async function deleteContinuityRecord(
  systemId: string,
  rawId: unknown,
): Promise<ContinuityServiceResult<true>> {
  const validated = validateContinuityId(rawId);
  if (!validated.ok) return { ok: false, error: validated.error, status: 400 };

  const rows = await db
    .delete(continuityRecords)
    .where(and(
      eq(continuityRecords.id, validated.value),
      editableBy(systemId),
    ))
    .returning({ id: continuityRecords.id });

  if (rows.length === 0) return { ok: false, error: 'Record not found', status: 404 };

  return { ok: true, value: true };
}

export async function saveDraft(systemId: string, input: Record<string, unknown>): Promise<ContinuityServiceResult<true>> {
  if (input.systemId !== systemId) return { ok: false, error: 'Account changed', status: 409 };
  if (typeof input.id !== 'string' || !/^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/i.test(input.id)) {
    return { ok: false, error: 'Invalid draft id', status: 400 };
  }
  const result = validateContinuityCreate({
    kind: 'context',
    title: todayCopy[isLanguage(input.language) ? input.language : 'pt-BR'].quickNote,
    body: input.body, date: input.date,
  });
  if (!result.ok) return { ok: false, error: result.error, status: 400 };
  if (!result.value.body.trim()) return { ok: false, error: 'Missing draft text', status: 400 };
  // If a save succeeded but its response was lost, a retry is a no-op.
  await db.insert(continuityRecords).values({
    id: 'draft:' + createHash('sha256').update(systemId + ':' + input.id).digest('base64url'),
    systemId, kind: 'context', title: result.value.title,
    body: result.value.body, date: result.value.date,
    extra: JSON.stringify({ generatedTitle: 'quickNote' }),
  }).onConflictDoNothing({ target: continuityRecords.id });
  return { ok: true, value: true };
}
