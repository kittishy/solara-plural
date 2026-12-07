import { and, eq } from 'drizzle-orm';
import { requireAuth, ok } from '@/lib/api/helpers';
import { db } from '@/lib/db';
import { systems, systemNotes } from '@/lib/db/schema';

export async function GET() {
  const auth = await requireAuth();
  if (auth.error) return auth.error;
  const [note] = await db
    .select({ id: systemNotes.id, title: systemNotes.title })
    .from(systems)
    .innerJoin(systemNotes, and(
      eq(systemNotes.id, systems.pinnedNoteId),
      eq(systemNotes.systemId, systems.id),
    ))
    .where(eq(systems.id, auth.systemId));
  return ok(note ?? null, 200, { headers: { 'Cache-Control': 'private, no-store' } });
}
