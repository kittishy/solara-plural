import { and, eq, inArray, isNull, sql } from 'drizzle-orm';
import { revalidatePath } from 'next/cache';
import { db } from '@/lib/db';
import { frontEntries, members } from '@/lib/db/schema';
import {
  safeParseMemberIds,
  safeParseMemberTiers,
  serializeMemberIds,
  serializeMemberTiers,
} from '@/lib/front';

/** A detail request can target one archived profile. Batches must match the visible, reviewed list. */
export async function deleteMembers(systemId: string, target: string | ReadonlyMap<string, string>) {
  const ids = typeof target === 'string' ? [target] : Array.from(target.keys());
  const where = and(
    eq(members.systemId, systemId),
    inArray(members.id, ids),
    typeof target === 'string' ? undefined : eq(members.isArchived, 0),
  );

  // The active front stores JSON IDs without a foreign key. Serialize with
  // front changes and commit the entire batch and its front cleanup together.
  const deleted = await db.transaction(async (tx) => {
    await tx.execute(sql`select pg_advisory_xact_lock(hashtextextended(${systemId}, 0))`);
    if (typeof target !== 'string') {
      const rows = await tx.select({ id: members.id, name: members.name })
        .from(members).where(where).for('update');
      if (rows.length !== target.size || rows.some(row => target.get(row.id) !== row.name)) {
        return false;
      }
    }

    const removed = await tx.delete(members).where(where).returning({ id: members.id });
    if (!removed.length) return false;
    if (removed.length !== ids.length) throw new Error('Incomplete member deletion');

    const active = await tx.query.frontEntries.findFirst({
      where: and(eq(frontEntries.systemId, systemId), isNull(frontEntries.endedAt)),
    });
    if (!active) return true;
    const before = safeParseMemberIds(active.memberIds);
    const deletedIds = new Set(ids);
    const remaining = before.filter(id => !deletedIds.has(id));
    if (remaining.length === before.length) return true;

    const tiers = safeParseMemberTiers(active.memberTiers);
    for (const id of ids) delete tiers[id];
    await tx.update(frontEntries)
      .set(remaining.length ? {
        memberIds: serializeMemberIds(remaining),
        memberTiers: serializeMemberTiers(tiers),
      } : { endedAt: new Date() })
      .where(and(eq(frontEntries.id, active.id), eq(frontEntries.systemId, systemId)));
    return true;
  });

  if (deleted) {
    revalidatePath('/');
    revalidatePath('/members');
    revalidatePath('/front');
    if (typeof target === 'string') revalidatePath(`/members/${target}`);
    else revalidatePath('/members/[id]', 'page');
  }
  return deleted;
}
