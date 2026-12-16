import { isShareActive, parseShareExpiresAt } from '@/lib/friend-visibility';
import { and, desc, eq, inArray, isNull, or } from 'drizzle-orm';
import { db } from '@/lib/db';
import {
  frontEntries,
  members,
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

  const friendIds = friendships.map((friendship) => (
    friendship.systemAId === input.systemId ? friendship.systemBId : friendship.systemAId
  ));

  const [owner, visibleShares, frontMemberRows] = await Promise.all([
    db.query.systems.findFirst({
      columns: { name: true },
      where: eq(systems.id, input.systemId),
    }),
    db.query.systemFriendMemberShares.findMany({
      where: and(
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

  const ownerName = owner?.name ?? 'A friend';
  const memberNameById = new Map(frontMemberRows.map((member) => [member.id, member.name]));

  // An older background job may resume after another switch has committed.
  const active = await db.query.frontEntries.findFirst({
    columns: { id: true },
    where: and(eq(frontEntries.systemId, input.systemId), isNull(frontEntries.endedAt)),
    orderBy: [desc(frontEntries.startedAt), desc(frontEntries.id)],
  });
  if (active?.id !== input.entryId) return;

  const visibleByFriend = new Map<string, Set<string>>();
  for (const share of visibleShares) {
    // A delayed OS banner must never carry a name after the share has expired.
    if (!isShareActive(share)) continue;
    const set = visibleByFriend.get(share.friendSystemId) ?? new Set<string>();
    set.add(share.memberId);
    visibleByFriend.set(share.friendSystemId, set);
  }

  await Promise.all(friendIds.map(async (friendSystemId) => {
    const visibleMemberIds = visibleByFriend.get(friendSystemId) ?? new Set<string>();

    const { title, body } = formatFront(liveFrontFromParts({
      ownerName,
      activeEntryMemberIds: active ? input.memberIds : null,
      visibleMemberIds,
      nameById: memberNameById,
    }));

    const temporaryName = visibleShares.some((share) =>
      share.friendSystemId === friendSystemId && visibleMemberIds.has(share.memberId)
      && input.memberIds.includes(share.memberId) && parseShareExpiresAt(share.fieldVisibility)
    );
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
