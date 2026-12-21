import { defaultShareForOwner, resolveShare, shareForConfirmedFriend, type FriendShareRow } from '@/lib/friend-visibility';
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
import { createNotification } from '@/lib/notifications/create-notification';
import { liveFrontFromParts, formatFront } from './front-list-presentation';

export async function notifyFriendsAboutFrontChange(input: {
  systemId: string;
  memberIds: string[];
} & ({ event: 'started'; entryId: string } | { event: 'ended'; entryId?: never })) {
  const friendships = await db.query.systemFriendships.findMany({
    where: or(
      eq(systemFriendships.systemAId, input.systemId),
      eq(systemFriendships.systemBId, input.systemId),
    ),
  });

  if (friendships.length === 0) return;

  const friendshipByFriend = new Map(friendships.map((friendship) => [
    friendship.systemAId === input.systemId ? friendship.systemBId : friendship.systemAId,
    { id: friendship.id, defaultShare: defaultShareForOwner(friendship, input.systemId) },
  ]));
  const friendIds = Array.from(friendshipByFriend.keys());

  const [blocks, owner, visibleShares, frontMemberRows] = await Promise.all([
    db.query.systemBlocks.findMany({
      columns: { blockerSystemId: true, blockedSystemId: true },
      where: or(
        eq(systemBlocks.blockerSystemId, input.systemId),
        eq(systemBlocks.blockedSystemId, input.systemId),
      ),
    }),
    db.query.systems.findFirst({
      columns: { name: true, accountType: true, suspendedAt: true },
      where: eq(systems.id, input.systemId),
    }),
    db.query.systemFriendMemberShares.findMany({
      columns: { friendSystemId: true, memberId: true, visibility: true, fieldVisibility: true },
      where: and(
        inArray(systemFriendMemberShares.memberId, input.memberIds),
        eq(systemFriendMemberShares.ownerSystemId, input.systemId),
        inArray(systemFriendMemberShares.friendSystemId, friendIds),
      ),
    }),
    input.memberIds.length > 0
      ? db.query.members.findMany({
          columns: { id: true, name: true },
          where: and(
            eq(members.systemId, input.systemId),
            // Archived members are hidden from friend profiles — never name
            // them in the event-time snapshot either.
            eq(members.isArchived, 0),
            inArray(members.id, input.memberIds),
          ),
        })
      : Promise.resolve([] as Array<{ id: string; name: string }>),
  ]);

  if (owner?.accountType !== 'system' || owner.suspendedAt) return;
  const ownerName = owner.name;
  const memberNameById = new Map(frontMemberRows.map((member) => [member.id, member.name]));

  // An older background job may resume after another switch has committed.
  const active = await db.query.frontEntries.findFirst({
    columns: { id: true },
    where: and(eq(frontEntries.systemId, input.systemId), isNull(frontEntries.endedAt)),
    orderBy: [desc(frontEntries.startedAt), desc(frontEntries.id)],
  });
  if (active?.id !== input.entryId) return;

  const blocked = new Set(blocks.map((block) => block.blockerSystemId === input.systemId
    ? block.blockedSystemId : block.blockerSystemId));
  const byFriend = new Map<string, Map<string, FriendShareRow>>();
  for (const share of visibleShares) {
    const rows = byFriend.get(share.friendSystemId) ?? new Map<string, FriendShareRow>();
    rows.set(share.memberId, share);
    byFriend.set(share.friendSystemId, rows);
  }

  await Promise.all(friendIds.map(async (friendSystemId) => {
    const pair = friendshipByFriend.get(friendSystemId);
    if (!pair?.id || blocked.has(friendSystemId)) return;
    const shares = byFriend.get(friendSystemId);
    const visibleMemberIds = new Set<string>();
    let temporaryName = false;
    for (const memberId of input.memberIds) {
      if (!memberNameById.has(memberId)) continue;
      const grant = resolveShare(shareForConfirmedFriend(memberId, shares?.get(memberId), pair.id, pair.defaultShare));
      if (grant.effectiveVisibility === 'hidden') continue;
      visibleMemberIds.add(memberId);
      if (grant.expiresAt) temporaryName = true;
    }

    const { title, body } = formatFront(liveFrontFromParts({
      ownerName,
      activeEntryMemberIds: active ? input.memberIds : null,
      visibleMemberIds,
      nameById: memberNameById,
    }));

    await createNotification({
      recipientSystemId: friendSystemId,
      actorSystemId: input.systemId,
      type: 'friend_front_changed',
      title,
      body,
      push: { url: `/systems/${input.systemId}`, ...(temporaryName ? { body: 'Their front changed.' } : {}) },
    });
  }));
}
