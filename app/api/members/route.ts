import { deleteMembers } from './delete-members';
import { db } from '@/lib/db';
import { members } from '@/lib/db/schema';
import { eq, and, count } from 'drizzle-orm';
import { requireSystemAuth, isRecord, ok, err, parseJsonRecord } from '@/lib/api/helpers';
import { CACHE_FRESH_MEDIUM } from '@/lib/api/cache-headers';
import { createId } from '@paralleldrive/cuid2';
import { revalidatePath } from 'next/cache';
import { saveMemberCustomFieldValues } from '@/lib/member-custom-fields';
import { parseStoredTags, readOptionalString, readTags } from '@/lib/members/fields';
import { CAPS, firstCapViolation, tagsCapViolation, isValidAvatarUrl, isValidColor } from '@/lib/api/validate';

// GET /api/members — list all members for current system
export async function GET(request: Request) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;

  const url = new URL(request.url);
  const limit = Math.min(Math.max(parseInt(url.searchParams.get('limit') ?? '500', 10) || 500, 1), 500);
  const offset = Math.max(parseInt(url.searchParams.get('offset') ?? '0', 10) || 0, 0);

  const where = and(
    eq(members.systemId, auth.systemId),
    eq(members.isArchived, 0)
  );

  const [result, totalRow] = await Promise.all([
    db.query.members.findMany({
      columns: {
        id: true,
        name: true,
        pronouns: true,
        role: true,
        tags: true,
        color: true,
        avatarUrl: true,
      },
      where,
      orderBy: (m, { asc }) => [asc(m.name)],
      limit,
      offset,
    }),
    db.select({ value: count() }).from(members).where(where),
  ]);

  const total = totalRow[0]?.value ?? 0;

  const data = result.map((m) => ({
    ...m,
    tags: parseStoredTags(m.tags),
  }));

  return ok({ data, total }, 200, { headers: { ...CACHE_FRESH_MEDIUM } });
}

// POST /api/members — create a new member
export async function POST(request: Request) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;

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

  const now = new Date();
  const newMemberId = createId();
  // Member + custom-field values commit together: a failure midway must not
  // leave a member saved without (or with half) its field values behind.
  const { member: newMember, savedCustomFieldValues } = await db.transaction(async (tx) => {
    const [created] = await tx.insert(members).values({
      id:          newMemberId,
      systemId:    auth.systemId,
      name,
      pronouns:    readOptionalString(body.pronouns),
      avatarUrl,
      description: readOptionalString(body.description),
      color,
      role:        readOptionalString(body.role),
      tags:        tags.length > 0 ? JSON.stringify(tags) : null,
      notes:       readOptionalString(body.notes),
      isArchived:  0,
      createdAt:   now,
      updatedAt:   now,
    }).returning();

    const saved = await saveMemberCustomFieldValues(
      auth.systemId,
      newMemberId,
      body.customFieldValues,
      tx,
    );

    return { member: created, savedCustomFieldValues: saved };
  });

  revalidatePath('/');
  revalidatePath('/members');
  revalidatePath('/front');

  return ok({ ...newMember, tags, customFieldValues: savedCustomFieldValues }, 201);
}

// DELETE /api/members — remove exactly the profiles reviewed in the dialog.
export async function DELETE(request: Request) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;
  if (request.headers.get('X-Solara-System') !== auth.systemId) return err('Account changed', 403);

  const parsed = await parseJsonRecord(request);
  if (parsed.error) return parsed.error;
  const batch = parsed.data.members;
  if (!Array.isArray(batch) || !batch.length || batch.length > 500) return err('Invalid selection');

  const confirmed = new Map<string, string>();
  for (const item of batch) {
    if (!isRecord(item) || typeof item.id !== 'string' || !item.id.trim() ||
      item.id.length > 256 || confirmed.has(item.id) || typeof item.name !== 'string' ||
      !item.name.trim() || item.name.length > CAPS.memberName) return err('Invalid selection');
    confirmed.set(item.id, item.name);
  }
  const deleted = await deleteMembers(auth.systemId, confirmed);
  return deleted ? ok({ deleted: confirmed.size }) : err('Selection changed', 409);
}
