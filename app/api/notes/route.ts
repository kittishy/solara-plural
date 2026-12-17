import { db } from '@/lib/db';
import { systemNotes, systems } from '@/lib/db/schema';
import { eq } from 'drizzle-orm';
import { requireSystemAuth, ok, err, parseJsonRecord } from '@/lib/api/helpers';
import { createId } from '@paralleldrive/cuid2';
import { revalidatePath } from 'next/cache';
import { resolveOptionalOwnedMemberId } from '@/lib/api/member-ownership';
import { CAPS, firstCapViolation } from '@/lib/api/validate';

// GET /api/notes?limit=&offset=
// Bounded like every other list route (members 500, journal 50, history 100).
// The response stays a plain array so existing clients keep working.
export async function GET(request: Request) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;

  const { searchParams } = new URL(request.url);
  const limit = Math.min(Math.max(Number(searchParams.get('limit')) || 200, 1), 500);
  const offset = Math.max(Number(searchParams.get('offset')) || 0, 0);

  const notes = await db.query.systemNotes.findMany({
    columns: {
      id: true,
      title: true,
      content: true,
      memberId: true,
      category: true,
      isPrivate: true,
      updatedAt: true,
    },
    where: eq(systemNotes.systemId, auth.systemId),
    orderBy: (n, { desc }) => [desc(n.updatedAt)],
    limit,
    offset,
  });

  return ok(notes, 200, {
    headers: {
      // Personalized payload: no s-maxage (shared caches must never serve
      // one user's notes to another), Vary keeps any cache per-user.
      'Cache-Control': 'private, max-age=0, stale-while-revalidate=120',
      'Vary': 'Cookie',
    },
  });
}

// POST /api/notes
export async function POST(request: Request) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;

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

  const member = await resolveOptionalOwnedMemberId(auth.systemId, body.memberId);
  if (!member.ok) return err(member.error, 400);

  const now = new Date();
  const values = {
    id:        createId(),
    systemId:  auth.systemId,
    memberId:  member.memberId,
    title:     typeof body.title === 'string' ? body.title.trim() || null : null,
    content,
    category:  typeof body.category === 'string' ? body.category : null,
    isPrivate: body.isPrivate === false ? 0 : 1,
    createdAt: now,
    updatedAt: now,
  };
  const note = body.isPinned === true
    ? await db.transaction(async (tx) => {
        const rows = await tx.insert(systemNotes).values(values).returning();
        await tx.update(systems).set({ pinnedNoteId: rows[0].id, updatedAt: now })
          .where(eq(systems.id, auth.systemId));
        return rows;
      })
    : await db.insert(systemNotes).values(values).returning();

  revalidatePath('/');
  revalidatePath('/notes');

  return ok(note[0], 201);
}
