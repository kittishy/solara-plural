import { defaultShareForOwner, isShareActive, shareForConfirmedFriend } from '@/lib/friend-visibility';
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

// Resolve the latest permitted names for cross-instance SSE delivery.
export interface LiveFront {
  ownerName: string;
  active: boolean;
  visibleNames: string[];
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

export function formatFront(live: LiveFront) {
  const title = `Front · ${live.ownerName}`;
  const body = !live.active
    ? 'No one in front.'
    : live.visibleNames.join(', ') || 'Their front changed.';

  return { title, body };
}

export async function loadLiveFront(recipientSystemId: string, ownerSystemId: string): Promise<LiveFront | null> {
  // Only current friends may see live front state. After unfriend/block the
  // shares are deleted (names already filtered), but owner name and
  // activeness would still leak through this read-time rewrite for as long
  // as the notification row is retained.
  const [friendship, block] = await Promise.all([
    db.query.systemFriendships.findFirst({
      columns: { id: true, systemAId: true, systemBId: true, defaultShareA: true, defaultShareB: true },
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
      columns: { name: true, accountType: true, suspendedAt: true },
      where: eq(systems.id, ownerSystemId),
    }),
    db.query.frontEntries.findFirst({
      columns: { memberIds: true },
      where: and(eq(frontEntries.systemId, ownerSystemId), isNull(frontEntries.endedAt)),
      orderBy: [desc(frontEntries.startedAt), desc(frontEntries.id)],
    }),
  ]);

  if (owner?.accountType !== 'system' || owner.suspendedAt) return null;
  const ownerName = owner.name;
  if (!activeEntry) {
    return { ownerName, active: false, visibleNames: [] };
  }

  const memberIds = parseMemberIds(activeEntry.memberIds);
  if (memberIds.length === 0) {
    return { ownerName, active: true, visibleNames: [] };
  }

  const [visibleShares, memberRows] = await Promise.all([
    db.query.systemFriendMemberShares.findMany({
      columns: { memberId: true, visibility: true, fieldVisibility: true },
      where: and(
        inArray(systemFriendMemberShares.memberId, memberIds),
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

  const defaultShare = defaultShareForOwner(friendship, ownerSystemId);
  const byMember = new Map(visibleShares.map((share) => [share.memberId, share]));
  const visibleMemberIds = new Set(memberRows
    .map((member) => member.id)
    .filter((id) => isShareActive(shareForConfirmedFriend(id, byMember.get(id), friendship.id, defaultShare))),
  );
  const nameById = new Map(memberRows.map((member) => [member.id, member.name]));
  return liveFrontFromParts({ ownerName, activeEntryMemberIds: memberIds, visibleMemberIds, nameById });
}
