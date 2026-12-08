import { db } from '@/lib/db';
import { frontEntries, members } from '@/lib/db/schema';
import { eq, and, isNull, sql } from 'drizzle-orm';
import { parseMemberIds } from '@/lib/front';
import { requireAuth, ok, err, parseJsonRecord } from '@/lib/api/helpers';
import { revalidatePath } from 'next/cache';
import { readMemberCustomFieldValues, saveMemberCustomFieldValues } from '@/lib/member-custom-fields';
import { parseStoredTags, readOptionalString, readTags } from '@/lib/members/fields';
import { CAPS, firstCapViolation, tagsCapViolation, isValidAvatarUrl } from '@/lib/api/validate';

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

  const updated = await db.update(members)
    .set({
      name,
      pronouns:    readOptionalString(body.pronouns),
      avatarUrl,
      description: readOptionalString(body.description),
      color:       readOptionalString(body.color),
      role:        readOptionalString(body.role),
      tags:        tags.length > 0 ? JSON.stringify(tags) : null,
      notes:       body.notes === undefined ? undefined : readOptionalString(body.notes),
      updatedAt:   new Date(),
    })
    .where(and(eq(members.id, id), eq(members.systemId, auth.systemId)))
    .returning();

  if (!updated.length) return err('Member not found', 404);
  const savedCustomFieldValues = await saveMemberCustomFieldValues(auth.systemId, id, body.customFieldValues);
  revalidatePath('/');
  revalidatePath('/members');
  revalidatePath('/front');
  revalidatePath(`/members/${id}`);
  return ok({ ...updated[0], tags, customFieldValues: savedCustomFieldValues });
}

export async function PATCH(request: Request, { params }: Params) {
  const auth = await requireAuth();
  if (auth.error) return auth.error;
  const parsed = await parseJsonRecord(request);
  if (parsed.error) return parsed.error;
  const { isArchived } = parsed.data;
  if (typeof isArchived !== 'boolean') return err('isArchived must be a boolean');
  const { id } = await params;

  const result = await db.transaction(async (tx) => {
    // Use the same lock as front writes so another device cannot add the
    // member to the front between this check and the archive update.
    await tx.execute(sql`select pg_advisory_xact_lock(hashtextextended(${auth.systemId}, 0))`);
    if (isArchived) {
      const current = await tx.query.frontEntries.findFirst({
        columns: { memberIds: true },
        where: and(eq(frontEntries.systemId, auth.systemId), isNull(frontEntries.endedAt)),
      });
      if (current && parseMemberIds(current.memberIds).includes(id)) {
        return err('Remove this member from the current front before archiving.', 409);
      }
    }
    const [updated] = await tx.update(members)
      .set({ isArchived: Number(isArchived), updatedAt: new Date() })
      .where(and(eq(members.id, id), eq(members.systemId, auth.systemId)))
      .returning({ id: members.id, isArchived: members.isArchived });
    return updated ? ok(updated) : err('Member not found', 404);
  });
  if (result.ok) {
    for (const path of ['/', '/members', '/front', '/front/history', `/members/${id}`]) revalidatePath(path);
  }
  return result;
}

// DELETE /api/members/[id]
export async function DELETE(_req: Request, { params }: Params) {
  const auth = await requireAuth();
  if (auth.error) return auth.error;

  const { id } = await params;

  const deleted = await db.delete(members)
    .where(and(eq(members.id, id), eq(members.systemId, auth.systemId)))
    .returning();

  if (!deleted.length) return err('Member not found', 404);
  revalidatePath('/');
  revalidatePath('/members');
  revalidatePath('/front');
  revalidatePath(`/members/${id}`);
  return ok({ deleted: true });
}
