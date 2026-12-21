import { visibleFrontMembers } from '@/lib/friend-front';
import {
  defaultShareForOwner,
  friendSharePresets,
  parseFriendSharePreset,
  parseShareDurationHours,
  resolveFriendDefault,
  resolveShare,
  shareForConfirmedFriend,
  serializeFriendDefault,
  serializeShareFieldVisibility,
  shareExpiryFromHours,
  visibleMemberFromShare,
} from '@/lib/friend-visibility';
import { createId } from '@paralleldrive/cuid2';
import { and, desc, eq, or, isNull } from 'drizzle-orm';
import { revalidatePath } from 'next/cache';
import { db, type DB } from '@/lib/db';
import {
  frontEntries,
  members,
  systemBlocks,
  systemFriendMemberShares,
  systemFriendships,
  systems,
} from '@/lib/db/schema';
import { err, ok, requireSystemAuth, parseJsonRecord } from '@/lib/api/helpers';
import {
  canonicalFriendPair,
  defaultFieldVisibilityForLevel,
  friendShareFieldKeys,
  parseFriendMemberFieldVisibility,
  parseFriendMemberVisibility,
} from '@/lib/friends';

type Params = { params: Promise<{ friendSystemId: string }> };
type Transaction = Parameters<Parameters<DB['transaction']>[0]>[0];

async function ensureActiveFriendship(ownerSystemId: string, friendSystemId: string, tx?: Transaction) {
  const pair = canonicalFriendPair(ownerSystemId, friendSystemId);
  const where = and(
    eq(systemFriendships.systemAId, pair.systemAId),
    eq(systemFriendships.systemBId, pair.systemBId),
  );
  // A write must finish before unfriend/block can delete this pair and
  // its exceptions. Lock first, then recheck blocks inside the transaction.
  const friendship = tx
    ? (await tx.select().from(systemFriendships).where(where).for('update'))[0]
    : await db.query.systemFriendships.findFirst({ where });
  const connection = tx ?? db;

  const [block, friendAccount] = await Promise.all([
    connection.query.systemBlocks.findFirst({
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
    connection.query.systems.findFirst({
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

  return { friend: friendAccount, friendship, defaultValue: defaultShareForOwner(friendship, ownerSystemId) } as const;
}

function describeDefault(value: string | null) {
  const { effectiveVisibility, fieldVisibility } = resolveFriendDefault(value);
  return { visibility: effectiveVisibility, fieldVisibility };
}

// GET /api/friends/sharing/[friendSystemId]
// Returns per-member visibility for the signed-in owner system.
export async function GET(request: Request, { params }: Params) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;

  const { friendSystemId } = await params;
  if (!friendSystemId) return err('Friend account is required.', 400);
  if (friendSystemId === auth.systemId) return err('Self sharing is not supported.', 400);

  const relationship = await ensureActiveFriendship(auth.systemId, friendSystemId);
  if ('error' in relationship) return relationship.error;

  const [ownedMembers, shareRows, activeFront] = await Promise.all([
    db.query.members.findMany({
      columns: {
        id: true,
        name: true,
        isArchived: true,
        pronouns: true,
        description: true,
        role: true,
        tags: true,
        color: true,
        avatarUrl: true,
      },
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
  const grantFor = (memberId: string) =>
    shareForConfirmedFriend(memberId, shareByMemberId.get(memberId), relationship.friendship.id, relationship.defaultValue);
  const preview = ownedMembers.flatMap((member) => {
    const visible = visibleMemberFromShare(member, grantFor(member.id), now);
    return visible ? [visible] : [];
  });
  return ok(
    {
      ownerId: auth.systemId,
      friend: relationship.friend,
      defaultShare: describeDefault(relationship.defaultValue),
      preview,
      frontIds: activeFront ? visibleFrontMembers(activeFront.memberIds, preview).map((m) => m.id) : [],
      members: ownedMembers.map((member) => {
        const row = shareByMemberId.get(member.id);
        const resolved = resolveShare(grantFor(member.id), now);
        return {
          id: member.id,
          name: member.name,
          isArchived: member.isArchived === 1,
          inherited: !row,
          visibility: resolved.effectiveVisibility,
          fieldVisibility: resolved.fieldVisibility,
          expiresAt: resolved.expiresAt,
          updatedAt: row?.updatedAt ?? null,
        };
      }),
    },
    200,
    { headers: { 'Cache-Control': 'private, no-store' } },
  );
}

function sharingOptions(body: Record<string, unknown>) {
  const presetId = parseFriendSharePreset(body.preset);
  if ('preset' in body && !presetId) return null;
  const preset = presetId && friendSharePresets[presetId];
  const visibility = preset?.visibility ?? parseFriendMemberVisibility(body.visibility);
  const duration = parseShareDurationHours(body.durationHours);
  if (!visibility || !duration.ok || (preset && 'visibility' in body && body.visibility !== visibility))
    return null;

  const customFields = parseFriendMemberFieldVisibility(body.fieldVisibility);
  if ('fieldVisibility' in body && (!customFields || preset)) return null;
  const fieldVisibility =
    preset?.fieldVisibility ?? customFields ?? defaultFieldVisibilityForLevel(visibility);
  const expiresAt = visibility !== 'hidden' && duration.hours ? shareExpiryFromHours(duration.hours) : null;
  return {
    visibility,
    fieldVisibility,
    expiresAt,
    stored: serializeShareFieldVisibility(fieldVisibility, expiresAt),
  };
}

type Options = NonNullable<ReturnType<typeof sharingOptions>>;
type Change =
  | { kind: 'default'; options: Options }
  | { kind: 'bulk'; options: Options }
  | { kind: 'inherit'; memberId: string }
  | { kind: 'individual'; memberId: string; options: Options };

function parseChange(body: Record<string, unknown>, bulk: boolean): Change | null {
  if ('inherit' in body) {
    const memberId = typeof body.memberId === 'string' ? body.memberId.trim() : '';
    if (bulk || !memberId || body.inherit !== true || Object.keys(body).length !== 2) return null;
    return { kind: 'inherit', memberId };
  }

  const options = sharingOptions(body);
  if (!options) return null;
  if ('scope' in body) {
    // A default has no expiry and must never be mistaken for "apply to all".
    if (bulk || body.scope !== 'default' || body.durationHours != null) return null;
    const allowed = 'preset' in body
      ? ['scope', 'preset', 'durationHours']
      : ['scope', 'visibility', 'fieldVisibility', 'durationHours'];
    if (Object.keys(body).some(key => !allowed.includes(key))) return null;
    if ('fieldVisibility' in body) {
      const fields = body.fieldVisibility as Record<string, unknown>;
      const keys: readonly string[] = friendShareFieldKeys;
      if (Object.entries(fields).some(([key, flag]) => !keys.includes(key) || typeof flag !== 'boolean')) return null;
    }
    return { kind: 'default', options };
  }
  // Older bulk clients may also send memberId. PATCH has always targeted
  // every active profile and never affects future members.
  if (bulk) return { kind: 'bulk', options };
  const memberId = typeof body.memberId === 'string' ? body.memberId.trim() : '';
  return memberId ? { kind: 'individual', memberId, options } : null;
}

async function saveExceptions(
  tx: Transaction,
  ownerSystemId: string,
  friendSystemId: string,
  profiles: { id: string }[],
  { visibility, stored }: Options,
) {
  if (!profiles.length) return;
  const now = new Date();
  await tx.insert(systemFriendMemberShares)
    .values(profiles.map(({ id }) => ({
      id: createId(),
      ownerSystemId,
      friendSystemId,
      memberId: id,
      visibility,
      fieldVisibility: stored,
      createdAt: now,
      updatedAt: now,
    })))
    .onConflictDoUpdate({
      target: [
        systemFriendMemberShares.ownerSystemId,
        systemFriendMemberShares.friendSystemId,
        systemFriendMemberShares.memberId,
      ],
      set: { visibility, fieldVisibility: stored, updatedAt: now },
    });
}

async function changeSharing(request: Request, { params }: Params, bulk: boolean) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;
  const ownerSystemId = auth.systemId;
  const { friendSystemId } = await params;
  if (!friendSystemId || friendSystemId === ownerSystemId) return err('Invalid friend account.', 400);
  const parsed = await parseJsonRecord(request);
  if (parsed.error) return parsed.error;
  const change = parseChange(parsed.data, bulk);
  if (!change) return err('Invalid sharing settings.', 400);

  const response = await db.transaction(async tx => {
    const relationship = await ensureActiveFriendship(ownerSystemId, friendSystemId, tx);
    if (relationship.error) return relationship.error;
    const { friendship, friend, defaultValue } = relationship;

    if (change.kind === 'default') {
      const { visibility, fieldVisibility } = change.options;
      const value = serializeFriendDefault(visibility, fieldVisibility);
      const isA = friendship.systemAId === ownerSystemId;
      if (!isA && friendship.systemBId !== ownerSystemId) return err('Invalid friendship.', 403);
      await tx.update(systemFriendships)
        .set(isA ? { defaultShareA: value } : { defaultShareB: value })
        .where(eq(systemFriendships.id, friendship.id));
      return ok({ defaultShare: describeDefault(value) });
    }

    if (change.kind === 'bulk') {
      const profiles = await tx.query.members.findMany({
        columns: { id: true },
        where: and(eq(members.systemId, ownerSystemId), eq(members.isArchived, 0)),
      });
      await saveExceptions(tx, ownerSystemId, friendSystemId, profiles, change.options);
      const { visibility, expiresAt } = change.options;
      return ok({ visibility, expiresAt, count: profiles.length });
    }

    const revoke = change.kind === 'individual' && change.options.visibility === 'hidden';
    const member = await tx.query.members.findFirst({
      columns: { id: true, name: true },
      where: and(
        eq(members.systemId, ownerSystemId),
        eq(members.id, change.memberId),
        revoke ? undefined : eq(members.isArchived, 0),
      ),
    });
    if (!member) return err('Member not found for your system.', 404);

    if (change.kind === 'inherit') {
      // An explicit reset is the only operation that removes an exception.
      await tx.delete(systemFriendMemberShares).where(and(
        eq(systemFriendMemberShares.ownerSystemId, ownerSystemId),
        eq(systemFriendMemberShares.friendSystemId, friendSystemId),
        eq(systemFriendMemberShares.memberId, member.id),
      ));
      return ok({ friend, member, inherited: true, ...describeDefault(defaultValue), expiresAt: null });
    }
    await saveExceptions(tx, ownerSystemId, friendSystemId, [member], change.options);
    const { visibility, fieldVisibility, expiresAt } = change.options;
    return ok({ friend, member, inherited: false, visibility, fieldVisibility, expiresAt });
  });

  if (response.ok) revalidatePath('/friends');
  return response;
}

// PATCH remains a one-time update to all currently active members.
export async function PATCH(request: Request, context: Params) {
  return changeSharing(request, context, true);
}

// PUT sets a permanent default, writes an individual exception, or explicitly restores inheritance.
export async function PUT(request: Request, context: Params) {
  return changeSharing(request, context, false);
}
