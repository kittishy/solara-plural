import { auth } from '@/lib/auth/config';
import { db } from '@/lib/db';
import { systems } from '@/lib/db/schema';
import { eq } from 'drizzle-orm';
import { NextResponse } from 'next/server';

export async function getSystemId(): Promise<string | null> {
  const session = await auth();
  return session?.user?.id ?? null;
}

export function ok<T>(
  data: T,
  status = 200,
  init?: { headers?: Record<string, string> }
) {
  return NextResponse.json(
    { success: true, data },
    { status, headers: init?.headers }
  );
}

export function err(message: string, status = 400) {
  return NextResponse.json({ success: false, error: message }, { status });
}

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

export async function parseJsonBody<T = unknown>(
  request: Request,
): Promise<
  { data: T; error?: never } | { data?: never; error: NextResponse }
> {
  try {
    return { data: await request.json() as T };
  } catch {
    return { error: err('Invalid JSON payload', 400) };
  }
}

export async function parseJsonRecord(
  request: Request,
): Promise<
  { data: Record<string, unknown>; error?: never } | { data?: never; error: NextResponse }
> {
  const parsed = await parseJsonBody<unknown>(request);
  if (parsed.error) return { error: parsed.error };
  if (!isRecord(parsed.data)) return { error: err('JSON payload must be an object', 400) };
  return { data: parsed.data };
}

export async function requireAuth(request?: Request): Promise<
  { systemId: string; error?: never } | { systemId?: never; error: NextResponse }
> {
  const systemId = await getSystemId();
  if (!systemId) return { error: err('Unauthorized', 401) };

  // A tab opened under another account must never mix snapshots or save a
  // pending mutation under the new session. This only constrains the JWT.
  const expected = request?.headers.get('X-Solara-System');
  if (expected != null && expected !== systemId) return { error: err('Account changed', 403) };

  // The JWT alone is stale state: suspension, deletion, and account-type
  // changes after login must take effect immediately, not at token expiry.
  // One PK lookup per API call keeps every handler honest.
  const account = await db.query.systems.findFirst({
    columns: { suspendedAt: true },
    where: eq(systems.id, systemId),
  });
  if (!account) return { error: err('Unauthorized', 401) };
  if (account.suspendedAt) return { error: err('Account suspended', 403) };

  return { systemId };
}

export async function requireSystemAuth(): Promise<
  { systemId: string; error?: never } | { systemId?: never; error: NextResponse }
> {
  const session = await auth();
  const systemId = session?.user?.id ?? null;
  if (!systemId) return { error: err('Unauthorized', 401) };

  const account = await db.query.systems.findFirst({
    columns: { suspendedAt: true, accountType: true },
    where: eq(systems.id, systemId),
  });
  if (!account) return { error: err('Unauthorized', 401) };
  if (account.suspendedAt) return { error: err('Account suspended', 403) };
  if (account.accountType === 'singlet') {
    return { error: err('This feature is only available for system accounts', 403) };
  }
  return { systemId };
}
