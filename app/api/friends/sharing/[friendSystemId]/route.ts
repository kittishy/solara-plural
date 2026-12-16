import { visibleFrontMembers } from '@/lib/friend-front';
import {
  friendSharePresets, parseFriendSharePreset, parseShareDurationHours, resolveShare,
  serializeShareFieldVisibility, shareExpiryFromHours, visibleMemberFromShare,
} from '@/lib/friend-visibility';
import { createId } from '@paralleldrive/cuid2';
import { and, desc, eq, or, isNull } from 'drizzle-orm';
import { revalidatePath } from 'next/cache';
import { db } from '@/lib/db';
import { frontEntries, members, systemBlocks, systemFriendMemberShares, systemFriendships, systems } from '@/lib/db/schema';
import { err, ok, requireAuth, parseJsonRecord } from '@/lib/api/helpers';
import {
  canonicalFriendPair,
  defaultFieldVisibilityForLevel,
  parseFriendMemberFieldVisibility,
  parseFriendMemberVisibility,
} from '@/lib/friends';

type Params = { params: Promise<{ friendSystemId: string }> };

async function ensureActiveFriendship(ownerSystemId: string, friendSystemId: string) {
  const pair = canonicalFriendPair(ownerSystemId, friendSystemId);

  const [friendship, block, friendAccount] = await Promise.all([
    db.query.systemFriendships.findFirst({
      where: and(
        eq(systemFriendships.systemAId, pair.systemAId),
        eq(systemFriendships.systemBId, pair.systemBId),
      ),
    }),
    db.query.systemBlocks.findFirst({
      where: or(
        and(
          eq(systemBlocks.blockerSystemId, ownerSystemId),
          eq(systemBlocks.blockedSystemId, friendSystemId),
        ),
        and(
          eq(systemBlocks.blockerSystemId, friendSystemId),
          eq(systemBlocks.blockedSystemId, ownerSystemId),
        ),
      ),
    }),
    db.query.systems.findFirst({
      columns: { id: true, name: true, accountType: true },
      where: eq(systems.id, friendSystemId),
    }),
  ]);

  if (!friendAccount) {
    return { error: err('Friend account not found.', 404) } as const;
  }

  if (block) {
    return { error: err('Sharing is unavailable while either account is blocked.', 403) } as const;
  }

  if (!friendship) {
    return { error: err('Active friendship required to configure sharing.', 404) } as const;
  }

  return { friend: friendAccount } as const;
}

// GET /api/friends/sharing/[friendSystemId]
// Returns per-member visibility for the signed-in owner system.
export async function GET(_request: Request, { params }: Params) {
  const auth = await requireAuth();
  if (auth.error) return auth.error;

  const { friendSystemId } = await params;
  if (!friendSystemId) return err('Friend account is required.', 400);
  if (friendSystemId === auth.systemId) return err('Self sharing is not supported.', 400);

  const relationship = await ensureActiveFriendship(auth.systemId, friendSystemId);
  if ('error' in relationship) return relationship.error;

  const [ownedMembers, shareRows, activeFront] = await Promise.all([
    db.query.members.findMany({
      columns: { id: true, name: true, isArchived: true, pronouns: true, description: true, role: true, tags: true, color: true, avatarUrl: true },
      where: eq(members.systemId, auth.systemId),
      orderBy: (member, { asc }) => [asc(member.name)],
    }),
    db.query.systemFriendMemberShares.findMany({
      columns: { memberId: true, visibility: true, fieldVisibility: true, updatedAt: true },
      where: and(
        eq(systemFriendMemberShares.ownerSystemId, auth.systemId),
        eq(systemFriendMemberShares.friendSystemId, friendSystemId),
      ),
    }),
    db.query.frontEntries.findFirst({
      columns: { memberIds: true },
      where: and(eq(frontEntries.systemId, auth.systemId), isNull(frontEntries.endedAt)),
      orderBy: [desc(frontEntries.startedAt), desc(frontEntries.id)],
    }),
  ]);

  const shareByMemberId = new Map(shareRows.map((row) => [row.memberId, row]));

  const now = new Date();
  const preview = ownedMembers.flatMap((member) => {
    const visible = visibleMemberFromShare(member, shareByMemberId.get(member.id), now);
    return visible ? [visible] : [];
  });
  return ok({
    friend: relationship.friend,
    preview,
    frontIds: activeFront ? visibleFrontMembers(activeFront.memberIds, preview).map((m) => m.id) : [],
    members: ownedMembers.map((member) => {
      const row = shareByMemberId.get(member.id);
      const resolved = resolveShare(row, now);
      return {
        id: member.id,
        name: member.name,
        isArchived: member.isArchived === 1,
        visibility: resolved.effectiveVisibility,
        fieldVisibility: resolved.fieldVisibility,
        expiresAt: resolved.expiresAt,
        updatedAt: row?.updatedAt ?? null,
      };
    }),
  }, 200, { headers: { 'Cache-Control': 'private, no-store' } });
}

function sharingOptions(body: Record<string, unknown>, individual = false) {
  const presetId = parseFriendSharePreset(body.preset);
  if ('preset' in body && !presetId) return null;
  const preset = presetId && friendSharePresets[presetId];
  const visibility = preset?.visibility ?? parseFriendMemberVisibility(body.visibility);
  const duration = parseShareDurationHours(body.durationHours);
  if (!visibility || !duration.ok || (preset && 'visibility' in body && body.visibility !== visibility)) return null;

  const individualFields = individual ? parseFriendMemberFieldVisibility(body.fieldVisibility) : null;
  if ('fieldVisibility' in body && (!individualFields || preset)) return null;
  const fieldVisibility = preset?.fieldVisibility ?? individualFields ?? defaultFieldVisibilityForLevel(visibility);
  const expiresAt = visibility !== 'hidden' && duration.hours ? shareExpiryFromHours(duration.hours) : null;
  return { visibility, fieldVisibility, expiresAt, stored: serializeShareFieldVisibility(fieldVisibility, expiresAt) };
}

// PATCH /api/friends/sharing/[friendSystemId]
// Body: { preset, durationHours? } or legacy { visibility }
// Sets ALL non-archived members to the given visibility level atomically.
export async function PATCH(request: Request, { params }: Params) {
  const auth = await requireAuth();
  if (auth.error) return auth.error;

  const { friendSystemId } = await params;
  if (!friendSystemId) return err('Friend account is required.', 400);
  if (friendSystemId === auth.systemId) return err('Self sharing is not supported.', 400);

  const relationship = await ensureActiveFriendship(auth.systemId, friendSystemId);
  if ('error' in relationship) return relationship.error;

  const parsed = await parseJsonRecord(request);
  if (parsed.error) return parsed.error;
  const body = parsed.data;

  const options = sharingOptions(body);
  if (!options) return err('Invalid sharing settings.', 400);
  const { visibility, stored, expiresAt } = options;

  const ownedMembers = await db.query.members.findMany({
    columns: { id: true },
    where: and(eq(members.systemId, auth.systemId), eq(members.isArchived, 0)),
  });

  if (visibility === 'hidden') {
    await db
      .delete(systemFriendMemberShares)
      .where(and(
        eq(systemFriendMemberShares.ownerSystemId, auth.systemId),
        eq(systemFriendMemberShares.friendSystemId, friendSystemId),
      ));
  } else {
    const now = new Date();

    await db.transaction(async (tx) => {
      await tx
        .delete(systemFriendMemberShares)
        .where(and(
          eq(systemFriendMemberShares.ownerSystemId, auth.systemId),
          eq(systemFriendMemberShares.friendSystemId, friendSystemId),
        ));

      if (ownedMembers.length > 0) {
        await tx
          .insert(systemFriendMemberShares)
          .values(ownedMembers.map((member) => ({
            id: createId(),
            ownerSystemId: auth.systemId,
            friendSystemId,
            memberId: member.id,
            visibility,
            fieldVisibility: stored,
            createdAt: now,
            updatedAt: now,
          })));
      }
    });
  }

  revalidatePath('/friends');

  return ok({ visibility, expiresAt, count: ownedMembers.length });
}

// PUT /api/friends/sharing/[friendSystemId]
// Body: {
//   memberId: string,
//   visibility: "hidden" | "profile" | "full",
//   fieldVisibility?: { pronouns?: boolean, description?: boolean, avatarUrl?: boolean, color?: boolean, role?: boolean, tags?: boolean, notes?: boolean }
// }
export async function PUT(request: Request, { params }: Params) {
  const auth = await requireAuth();
  if (auth.error) return auth.error;

  const { friendSystemId } = await params;
  if (!friendSystemId) return err('Friend account is required.', 400);
  if (friendSystemId === auth.systemId) return err('Self sharing is not supported.', 400);

  const relationship = await ensureActiveFriendship(auth.systemId, friendSystemId);
  if ('error' in relationship) return relationship.error;

  const parsed = await parseJsonRecord(request);
  if (parsed.error) return parsed.error;
  const body = parsed.data;

  const memberId = typeof body.memberId === 'string' ? body.memberId.trim() : '';
  if (!memberId) return err('memberId is required.', 400);

  const options = sharingOptions(body, true);
  if (!options) return err('Invalid sharing settings.', 400);
  const { visibility, fieldVisibility, expiresAt, stored } = options;

  const ownedMember = await db.query.members.findFirst({
    columns: { id: true, name: true },
    where: and(
      eq(members.id, memberId),
      eq(members.systemId, auth.systemId),
    ),
  });

  if (!ownedMember) {
    return err('Member not found for your system.', 404);
  }

  const now = new Date();

  if (visibility === 'hidden') {
    await db
      .delete(systemFriendMemberShares)
      .where(and(
        eq(systemFriendMemberShares.ownerSystemId, auth.systemId),
        eq(systemFriendMemberShares.friendSystemId, friendSystemId),
        eq(systemFriendMemberShares.memberId, memberId),
      ));
  } else {
    await db
      .insert(systemFriendMemberShares)
      .values({
        id: createId(),
        ownerSystemId: auth.systemId,
        friendSystemId,
        memberId,
        visibility,
        fieldVisibility: stored,
        createdAt: now,
        updatedAt: now,
      })
      .onConflictDoUpdate({
        target: [
          systemFriendMemberShares.ownerSystemId,
          systemFriendMemberShares.friendSystemId,
          systemFriendMemberShares.memberId,
        ],
        set: {
          visibility,
          fieldVisibility: stored,
          updatedAt: now,
        },
      });
  }

  revalidatePath('/friends');

  return ok({
    friend: relationship.friend,
    member: {
      id: ownedMember.id,
      name: ownedMember.name,
    },
    visibility,
    fieldVisibility,
    expiresAt,
  });
}
