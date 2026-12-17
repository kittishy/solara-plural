import { err, ok, parseJsonRecord, requireSystemAuth } from '@/lib/api/helpers';
import {
  createContinuityRecord,
  deleteContinuityRecord,
  listContinuityRecords,
  saveDraft,
  updateContinuityRecord,
} from '@/lib/continuity/service';

// Continuity records are personalized private data: never let a shared cache
// store one system's payload for another.
const PRIVATE_HEADERS = {
  'Cache-Control': 'private, no-store',
  Vary: 'Cookie',
};

// GET /api/continuity — newest first, scoped to the authenticated system.
export async function GET(request: Request) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;

  const result = await listContinuityRecords(auth.systemId);
  if (!result.ok) return err(result.error, result.status);

  return ok({ items: result.value }, 200, { headers: PRIVATE_HEADERS });
}

// POST /api/continuity — { kind, title, body?, memberId?, date?, extra? }
export async function POST(request: Request) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;

  const parsed = await parseJsonRecord(request);
  if (parsed.error) return parsed.error;

  const result = await createContinuityRecord(auth.systemId, parsed.data);
  if (!result.ok) return err(result.error, result.status);

  return ok({ item: result.value }, 201);
}

// PATCH /api/continuity — { id, ...partial }
export async function PATCH(request: Request) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;

  const parsed = await parseJsonRecord(request);
  if (parsed.error) return parsed.error;

  const result = await updateContinuityRecord(auth.systemId, parsed.data);
  if (!result.ok) return err(result.error, result.status);

  return ok({ item: result.value });
}

// DELETE /api/continuity?id=...
export async function DELETE(request: Request) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;

  const id = new URL(request.url).searchParams.get('id');
  const result = await deleteContinuityRecord(auth.systemId, id);
  if (!result.ok) return err(result.error, result.status);

  return ok({ ok: true });
}

export async function PUT(request: Request) {
  const auth = await requireSystemAuth(request);
  if (auth.error) return auth.error;
  const parsed = await parseJsonRecord(request);
  if (parsed.error) return parsed.error;
  const result = await saveDraft(auth.systemId, parsed.data);
  if (!result.ok) return err(result.error, result.status);
  return ok({ ok: true });
}
