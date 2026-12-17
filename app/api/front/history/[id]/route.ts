import { db } from '@/lib/db';
import { frontEntries, members } from '@/lib/db/schema';
import { eq, and, inArray, sql } from 'drizzle-orm';
import { requireSystemAuth, ok, err, parseJsonRecord } from '@/lib/api/helpers';
import { CAPS } from '@/lib/api/validate';
import { parseDatetimeLocalValue, safeParseMemberTiers, serializeMemberIds, serializeMemberTiers, isFrontTier, FRONT_TIERS } from '@/lib/front';
import type { FrontTier } from '@/lib/front';
import { revalidatePath } from 'next/cache';

type RouteContext = {
  params: Promise<{ id: string }>;
};

export async function PUT(request: Request, { params }: RouteContext) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;

  const { id } = await params;
  const existing = await db.query.frontEntries.findFirst({
    where: and(eq(frontEntries.id, id), eq(frontEntries.systemId, auth.systemId)),
  });

  if (!existing) return err('Front entry not found', 404);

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

  // Take the same per-system advisory lock as front POST/DELETE so this
  // rewrite (which can target the active entry) cannot interleave with a
  // front switch and resurrect or duplicate the active entry.
  const updated = await db.transaction(async (tx) => {
    await tx.execute(
      sql`select pg_advisory_xact_lock(hashtextextended(${auth.systemId}, 0))`,
    );
    const [row] = await tx.update(frontEntries)
      .set({
        memberIds: serializeMemberIds(uniqueMemberIds),
        memberTiers: serializeMemberTiers(resolvedTiers),
        startedAt,
        endedAt,
        note: note || null,
      })
      .where(and(eq(frontEntries.id, id), eq(frontEntries.systemId, auth.systemId)))
      .returning();
    return row ?? null;
  });

  if (!updated) return err('Front entry not found', 404);

  revalidatePath('/');
  revalidatePath('/front');
  revalidatePath('/members');
  revalidatePath('/front/history');

  return ok({ ...updated, memberIds: uniqueMemberIds, memberTiers: resolvedTiers });
}
