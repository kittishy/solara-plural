import { and, desc, eq, inArray, isNull, or } from 'drizzle-orm';
import { db } from '@/lib/db';
import {
  frontEntries,
  members,
  systemBlocks,
  systemFriendMemberShares,
  systemFriendships,
  systems,
} from '@/lib/db/schema';

// Read-time presentation for `friend_front_changed` notifications.
//
// The stored row keeps the snapshot taken at event time (see
// front-change.ts, which also uses it for push). But when several front
// changes stack up, those snapshots confuse readers about who is in front
// RIGHT NOW — the user asked (during the Rust experiment, kept here) for
// the list to always describe the current front. So the notifications list
// recomputes title/body/visibleFrontCount from the actor's live front,
// filtered by what this recipient is allowed to see. Stored rows are never
// rewritten; push keeps the event-time snapshot.

export interface LiveFront {
  ownerName: string;
  active: boolean;
  visibleNames: string[];
}

export interface FriendFrontListRow {
  type: string;
  title: string;
  body: string;
  data: Record<string, unknown> | null;
  actorSystemId?: string | null;
}

export function parseMemberIds(raw: string): string[] {
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    // Mirror the TS creation path filtering: only string ids survive, and a
    // payload with any non-string entry is treated as unusable upstream.
    return parsed.every((item) => typeof item === 'string') ? (parsed as string[]) : [];
  } catch {
    return [];
  }
}

export function frontOwnerId(row: {
  actorSystemId?: string | null;
  data: Record<string, unknown> | null;
}): string | null {
  if (row.actorSystemId) return row.actorSystemId;
  const owner = row.data?.ownerSystemId;
  return typeof owner === 'string' && owner.length > 0 ? owner : null;
}

export function liveFrontFromParts(input: {
  ownerName: string;
  /** null when the owner has no active front entry. */
  activeEntryMemberIds: string[] | null;
  visibleMemberIds: ReadonlySet<string>;
  nameById: ReadonlyMap<string, string>;
}): LiveFront {
  if (input.activeEntryMemberIds === null) {
    return { ownerName: input.ownerName, active: false, visibleNames: [] };
  }
  const visibleNames = input.activeEntryMemberIds
    .filter((memberId) => input.visibleMemberIds.has(memberId))
    .map((memberId) => input.nameById.get(memberId))
    .filter((name): name is string => Boolean(name));
  return { ownerName: input.ownerName, active: true, visibleNames };
}

export function presentFriendFrontRow<T extends FriendFrontListRow>(row: T, live: LiveFront): T {
  const title = live.active
    ? `${live.ownerName} updated their front`
    : `${live.ownerName} ended their front`;
  const body = !live.active
    ? 'They are not listing anyone in front right now.'
    : live.visibleNames.length === 0
      ? 'Their front changed.'
      : `${live.visibleNames.join(', ')} ${live.visibleNames.length === 1 ? 'is' : 'are'} in front.`;

  let data = row.data;
  if (data && 'visibleFrontCount' in data) {
    data = { ...data, visibleFrontCount: live.visibleNames.length };
  }
  return { ...row, title, body, data };
}

async function loadLiveFront(recipientSystemId: string, ownerSystemId: string): Promise<LiveFront | null> {
  // Only current friends may see live front state. After unfriend/block the
  // shares are deleted (names already filtered), but owner name and
  // activeness would still leak through this read-time rewrite for as long
  // as the notification row is retained.
  const [friendship, block] = await Promise.all([
    db.query.systemFriendships.findFirst({
      columns: { id: true },
      where: or(
        and(eq(systemFriendships.systemAId, ownerSystemId), eq(systemFriendships.systemBId, recipientSystemId)),
        and(eq(systemFriendships.systemAId, recipientSystemId), eq(systemFriendships.systemBId, ownerSystemId)),
      ),
    }),
    db.query.systemBlocks.findFirst({
      columns: { id: true },
      where: or(
        and(eq(systemBlocks.blockerSystemId, ownerSystemId), eq(systemBlocks.blockedSystemId, recipientSystemId)),
        and(eq(systemBlocks.blockerSystemId, recipientSystemId), eq(systemBlocks.blockedSystemId, ownerSystemId)),
      ),
    }),
  ]);
  if (!friendship || block) return null;

  const [owner, activeEntry] = await Promise.all([
    db.query.systems.findFirst({
      columns: { name: true },
      where: eq(systems.id, ownerSystemId),
    }),
    db.query.frontEntries.findFirst({
      columns: { memberIds: true },
      where: and(eq(frontEntries.systemId, ownerSystemId), isNull(frontEntries.endedAt)),
      orderBy: [desc(frontEntries.startedAt), desc(frontEntries.id)],
    }),
  ]);

  const ownerName = owner?.name ?? 'A friend';
  if (!activeEntry) {
    return { ownerName, active: false, visibleNames: [] };
  }

  const memberIds = parseMemberIds(activeEntry.memberIds);
  if (memberIds.length === 0) {
    return { ownerName, active: true, visibleNames: [] };
  }

  const [visibleShares, memberRows] = await Promise.all([
    db.query.systemFriendMemberShares.findMany({
      columns: { memberId: true, visibility: true },
      where: and(
        eq(systemFriendMemberShares.ownerSystemId, ownerSystemId),
        eq(systemFriendMemberShares.friendSystemId, recipientSystemId),
      ),
    }),
    db.query.members.findMany({
      columns: { id: true, name: true },
      // Archived members are hidden from friend profiles; the live-front
      // rewrite must not resurrect their names here.
      where: and(
        eq(members.systemId, ownerSystemId),
        eq(members.isArchived, 0),
        inArray(members.id, memberIds),
      ),
    }),
  ]);

  const visibleMemberIds = new Set(
    visibleShares.filter((share) => share.visibility !== 'hidden').map((share) => share.memberId),
  );
  const nameById = new Map(memberRows.map((member) => [member.id, member.name]));
  return liveFrontFromParts({ ownerName, activeEntryMemberIds: memberIds, visibleMemberIds, nameById });
}

/**
 * Rewrites each `friend_front_changed` row in place (on copies) to describe
 * the actor's current front as visible to `recipientSystemId`. All other
 * rows pass through untouched, and stored rows are never modified.
 */
export async function enrichFriendFrontNotifications<T extends FriendFrontListRow>(
  rows: T[],
  recipientSystemId: string,
): Promise<T[]> {
  const ownerIds = new Set<string>();
  for (const row of rows) {
    if (row.type !== 'friend_front_changed') continue;
    const ownerId = frontOwnerId(row);
    if (ownerId) ownerIds.add(ownerId);
  }
  if (ownerIds.size === 0) return rows;

  const liveByOwner = new Map<string, LiveFront | null>();
  for (const ownerId of Array.from(ownerIds)) {
    liveByOwner.set(ownerId, await loadLiveFront(recipientSystemId, ownerId));
  }

  return rows.map((row) => {
    if (row.type !== 'friend_front_changed') return row;
    const ownerId = frontOwnerId(row);
    const live = ownerId ? liveByOwner.get(ownerId) : undefined;
    if (live === null) {
      // No longer friends (or blocked): generic copy only — no owner name,
      // no activeness, no member names from the event-time snapshot.
      const data = row.data && 'visibleFrontCount' in row.data
        ? { ...row.data, visibleFrontCount: 0 }
        : row.data;
      return { ...row, title: 'A friend updated their front', body: 'Their front changed.', data };
    }
    return live ? presentFriendFrontRow(row, live) : row;
  });
}
