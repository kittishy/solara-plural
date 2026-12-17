import { db } from '@/lib/db';
import { systemNotes, systems } from '@/lib/db/schema';
import { eq, and } from 'drizzle-orm';
import { requireSystemAuth, ok, err, parseJsonRecord } from '@/lib/api/helpers';
import { revalidatePath } from 'next/cache';
import { resolveOptionalOwnedMemberId } from '@/lib/api/member-ownership';
import { CAPS, firstCapViolation } from '@/lib/api/validate';

type Params = { params: Promise<{ id: string }> };

export async function GET(request: Request, { params }: Params) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;
  const { id } = await params;

  const note = await db.query.systemNotes.findFirst({
    where: and(eq(systemNotes.id, id), eq(systemNotes.systemId, auth.systemId)),
  });

  if (!note) return err('Note not found', 404);
  const system = await db.query.systems.findFirst({
    columns: { pinnedNoteId: true }, where: eq(systems.id, auth.systemId),
  });
  return ok({ ...note, isPinned: system?.pinnedNoteId === id }, 200, {
    headers: { 'Cache-Control': 'private, no-store' },
  });
}

export async function PUT(request: Request, { params }: Params) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;
  const { id } = await params;

  const parsed = await parseJsonRecord(request);
  if (parsed.error) return parsed.error;

  const body = parsed.data;
  const content = typeof body.content === 'string' ? body.content.trim() : '';
  if (!content) return err('Content is required');

  const capError = firstCapViolation([
    { label: 'Title', value: body.title, max: CAPS.noteTitle },
    { label: 'Content', value: content, max: CAPS.noteContent },
    { label: 'Category', value: body.category, max: CAPS.noteCategory },
  ]);
  if (capError) return err(capError);

  let memberId: string | null | undefined;
  if (Object.prototype.hasOwnProperty.call(body, 'memberId')) {
    const member = await resolveOptionalOwnedMemberId(auth.systemId, body.memberId);
    if (!member.ok) return err(member.error, 400);
    memberId = member.memberId;
  }

  const values = {
      title: typeof body.title === 'string' ? body.title.trim() || null : null,
      content,
      category: typeof body.category === 'string' ? body.category : null,
      memberId,
      isPrivate: typeof body.isPrivate === 'boolean' ? (body.isPrivate ? 1 : 0) : undefined,
      updatedAt: new Date(),
  };
  const owned = and(eq(systemNotes.id, id), eq(systemNotes.systemId, auth.systemId));
  const updated = typeof body.isPinned === 'boolean'
    ? await db.transaction(async (tx) => {
        const rows = await tx.update(systemNotes).set(values).where(owned).returning();
        if (rows.length) {
          // An old editor unpinning A must never remove a newer pin for B.
          await tx.update(systems).set({ pinnedNoteId: body.isPinned ? id : null, updatedAt: new Date() })
            .where(and(eq(systems.id, auth.systemId), body.isPinned ? undefined : eq(systems.pinnedNoteId, id)));
        }
        return rows;
      })
    : await db.update(systemNotes).set(values).where(owned).returning();

  if (!updated.length) return err('Note not found', 404);
  revalidatePath('/');
  revalidatePath('/notes');
  revalidatePath(`/notes/${id}`);
  return ok(updated[0]);
}

export async function DELETE(request: Request, { params }: Params) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;
  const { id } = await params;

  const deleted = await db.delete(systemNotes)
    .where(and(eq(systemNotes.id, id), eq(systemNotes.systemId, auth.systemId)))
    .returning();

  if (!deleted.length) return err('Note not found', 404);
  revalidatePath('/');
  revalidatePath('/notes');
  revalidatePath(`/notes/${id}`);
  return ok({ deleted: true });
}
