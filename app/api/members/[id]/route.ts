import { db } from '@/lib/db';
import { frontEntries, members } from '@/lib/db/schema';
import { eq, and, isNull, sql } from 'drizzle-orm';
import { requireAuth, ok, err, parseJsonRecord } from '@/lib/api/helpers';
import { revalidatePath } from 'next/cache';
import { readMemberCustomFieldValues, saveMemberCustomFieldValues } from '@/lib/member-custom-fields';
import { parseStoredTags, readOptionalString, readTags } from '@/lib/members/fields';
import { CAPS, firstCapViolation, tagsCapViolation, isValidAvatarUrl, isValidColor } from '@/lib/api/validate';
import {
  safeParseMemberIds,
  safeParseMemberTiers,
  serializeMemberIds,
  serializeMemberTiers,
} from '@/lib/front';

// Next.js 14 App Router: params is now a Promise — must be awaited in route handlers
type Params = { params: Promise<{ id: string }> };

// GET /api/members/[id]
export async function GET(_req: Request, { params }: Params) {
  const auth = await requireAuth();
  if (auth.error) return auth.error;

  const { id } = await params;

  const member = await db.query.members.findFirst({
    where: and(eq(members.id, id), eq(members.systemId, auth.systemId)),
  });

  if (!member) return err('Member not found', 404);
  const customFieldValues = await readMemberCustomFieldValues(auth.systemId, id);
  return ok({ ...member, tags: parseStoredTags(member.tags), customFieldValues });
}

// PUT /api/members/[id]
export async function PUT(request: Request, { params }: Params) {
  const auth = await requireAuth();
  if (auth.error) return auth.error;

  const { id } = await params;
  const parsed = await parseJsonRecord(request);
  if (parsed.error) return parsed.error;

  const body = parsed.data;
  const name = typeof body.name === 'string' ? body.name.trim() : '';
  const tags = readTags(body.tags);

  if (!name) return err('Name is required');
  if (!tags) return err('tags must be an array of strings');

  const capError = firstCapViolation([
    { label: 'Name', value: name, max: CAPS.memberName },
    { label: 'Pronouns', value: body.pronouns, max: CAPS.pronouns },
    { label: 'Role', value: body.role, max: CAPS.role },
    { label: 'Color', value: body.color, max: CAPS.color },
    { label: 'Description', value: body.description, max: CAPS.description },
    { label: 'Notes', value: body.notes, max: CAPS.memberNotes },
  ]) ?? tagsCapViolation(tags);
  if (capError) return err(capError);

  const avatarUrl = readOptionalString(body.avatarUrl);
  if (avatarUrl && !isValidAvatarUrl(avatarUrl.trim())) {
    return err('Avatar must be an https:// URL or an image data URL within the size limit');
  }

  const color = readOptionalString(body.color);
  if (color && !isValidColor(color)) {
    return err('Color must be a hex value like #8B5CF6');
  }

  // Member row + custom-field values commit together (see POST /api/members).
  const txResult = await db.transaction(async (tx) => {
    const [updatedRow] = await tx.update(members)
      .set({
        name,
        pronouns:    readOptionalString(body.pronouns),
        avatarUrl,
        description: readOptionalString(body.description),
        color,
        role:        readOptionalString(body.role),
        tags:        tags.length > 0 ? JSON.stringify(tags) : null,
        notes:       body.notes === undefined ? undefined : readOptionalString(body.notes),
        updatedAt:   new Date(),
      })
      .where(and(eq(members.id, id), eq(members.systemId, auth.systemId)))
      .returning();

    if (!updatedRow) return null;

    const savedCustomFieldValues = await saveMemberCustomFieldValues(
      auth.systemId,
      id,
      body.customFieldValues,
      tx,
    );

    return { updated: updatedRow, savedCustomFieldValues };
  });

  if (!txResult) return err('Member not found', 404);
  const { updated, savedCustomFieldValues } = txResult;
  revalidatePath('/');
  revalidatePath('/members');
  revalidatePath('/front');
  revalidatePath(`/members/${id}`);
  return ok({ ...updated, tags, customFieldValues: savedCustomFieldValues });
}

// DELETE /api/members/[id]
export async function DELETE(_req: Request, { params }: Params) {
  const auth = await requireAuth();
  if (auth.error) return auth.error;

  const { id } = await params;

  // Delete + front cleanup in one transaction under the per-system front
  // lock: the active front's memberIds is a JSON text column with no FK, so
  // deleting a fronting member would otherwise leave a phantom front (an
  // active entry pointing at nobody, shown as "no one in front").
  const deleted = await db.transaction(async (tx) => {
    await tx.execute(
      sql`select pg_advisory_xact_lock(hashtextextended(${auth.systemId}, 0))`,
    );

    const [row] = await tx.delete(members)
      .where(and(eq(members.id, id), eq(members.systemId, auth.systemId)))
      .returning({ id: members.id });

    if (!row) return false;

    const activeFront = await tx.query.frontEntries.findFirst({
      where: and(
        eq(frontEntries.systemId, auth.systemId),
        isNull(frontEntries.endedAt),
      ),
    });

    if (activeFront) {
      const remainingIds = safeParseMemberIds(activeFront.memberIds)
        .filter((memberId) => memberId !== id);
      const tiers = safeParseMemberTiers(activeFront.memberTiers);
      delete tiers[id];

      if (remainingIds.length === 0) {
        await tx.update(frontEntries)
          .set({ endedAt: new Date() })
          .where(eq(frontEntries.id, activeFront.id));
      } else {
        await tx.update(frontEntries)
          .set({
            memberIds: serializeMemberIds(remainingIds),
            memberTiers: serializeMemberTiers(tiers),
          })
          .where(eq(frontEntries.id, activeFront.id));
      }
    }

    return true;
  });

  if (!deleted) return err('Member not found', 404);
  revalidatePath('/');
  revalidatePath('/members');
  revalidatePath('/front');
  revalidatePath(`/members/${id}`);
  return ok({ deleted: true });
}
