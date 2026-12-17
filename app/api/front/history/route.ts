import { db } from '@/lib/db';
import { frontEntries, members } from '@/lib/db/schema';
import { eq, and, isNotNull, desc, inArray } from 'drizzle-orm';
import { requireSystemAuth, ok, err, parseJsonRecord } from '@/lib/api/helpers';
import { parsePaginationParams } from '@/lib/api/pagination';
import { CAPS } from '@/lib/api/validate';
import { createId } from '@paralleldrive/cuid2';
import { parseDatetimeLocalValue, safeParseMemberIds, safeParseMemberTiers, serializeMemberIds, serializeMemberTiers, isFrontTier, FRONT_TIERS } from '@/lib/front';
import type { FrontTier } from '@/lib/front';
import { revalidatePath } from 'next/cache';

// GET /api/front/history — front history
export async function GET(request: Request) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;

  const { searchParams } = new URL(request.url);
  const { limit, offset } = parsePaginationParams(searchParams);

  const history = await db.query.frontEntries.findMany({
    where: and(
      eq(frontEntries.systemId, auth.systemId),
      isNotNull(frontEntries.endedAt)
    ),
    orderBy: (f, { desc }) => [desc(f.startedAt), desc(f.id)],
    limit,
    offset,
  });

  // safeParse: one corrupt stored row must not 500 the whole history.
  const parsed = history.map((e) => ({
    ...e,
    memberIds: safeParseMemberIds(e.memberIds),
    memberTiers: safeParseMemberTiers(e.memberTiers),
  }));

  return ok(parsed, 200, {
    headers: {
      'Cache-Control': 'private, max-age=0, stale-while-revalidate=60',
      'Vary': 'Cookie',
    },
  });
}

// POST /api/front/history — create a retroactive front entry
export async function POST(request: Request) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;

  const parsed = await parseJsonRecord(request);
  if (parsed.error) return parsed.error;
  const body = parsed.data;

  const memberIds = Array.isArray(body.memberIds) ? body.memberIds : null;
  const startedAt = typeof body.startedAt === 'string' ? parseDatetimeLocalValue(body.startedAt) : null;
  const endedAt = typeof body.endedAt === 'string' ? parseDatetimeLocalValue(body.endedAt) : null;
  const note = typeof body.note === 'string' ? body.note.trim() : '';
  if (note.length > CAPS.frontNote) return err(`Note is too long (max ${CAPS.frontNote} characters)`);

  if (!memberIds || memberIds.length === 0) return err('memberIds must be a non-empty array');
  if (!startedAt || !endedAt) return err('startedAt and endedAt are required');
  if (endedAt < startedAt) return err('endedAt must be after startedAt');

  // Dedupe before counting: a duplicated valid id must not be falsely
  // rejected, and the stored entry should not repeat members.
  const uniqueMemberIds = Array.from(new Set(
    memberIds.filter((id): id is string => typeof id === 'string'),
  ));
  if (uniqueMemberIds.length === 0) return err('memberIds must be a non-empty array');

  const availableMembers = await db.query.members.findMany({
    where: and(eq(members.systemId, auth.systemId), inArray(members.id, uniqueMemberIds)),
  });

  if (availableMembers.length !== uniqueMemberIds.length) {
    return err('One or more memberIds are invalid');
  }

  // Validate optional memberTiers. Roles are optional per-member.
  let memberTiers: Record<string, FrontTier> | null = null;
  if (body.memberTiers !== undefined && body.memberTiers !== null) {
    if (typeof body.memberTiers !== 'object' || Array.isArray(body.memberTiers)) {
      return err('memberTiers must be an object mapping member IDs to tier values');
    }
    const tiers = body.memberTiers as Record<string, string>;
    for (const [memberId, tier] of Object.entries(tiers)) {
      if (!uniqueMemberIds.includes(memberId)) {
        return err(`memberTiers references member "${memberId}" not in memberIds`);
      }
      if (!isFrontTier(tier)) {
        return err(`Invalid tier "${tier}" for member "${memberId}". Must be one of: ${FRONT_TIERS.join(', ')}`);
      }
    }
    memberTiers = tiers as Record<string, FrontTier>;
  }

  const resolvedTiers = memberTiers ?? {};

  const created = await db.insert(frontEntries).values({
    id: createId(),
    systemId: auth.systemId,
    memberIds: serializeMemberIds(uniqueMemberIds),
    memberTiers: serializeMemberTiers(resolvedTiers),
    startedAt,
    endedAt,
    note: note || null,
    createdAt: new Date(),
  }).returning();

  revalidatePath('/');
  revalidatePath('/front');
  revalidatePath('/members');
  revalidatePath('/front/history');

  return ok({ ...created[0], memberIds: uniqueMemberIds, memberTiers: resolvedTiers }, 201);
}
