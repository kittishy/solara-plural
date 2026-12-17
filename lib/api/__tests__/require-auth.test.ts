import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  auth: vi.fn(),
  findSystem: vi.fn(),
}));

vi.mock('@/lib/auth/config', () => ({ auth: mocks.auth }));
vi.mock('@/lib/db', () => ({
  db: { query: { systems: { findFirst: mocks.findSystem } } },
}));

import { requireAuth, requireSystemAuth } from '../helpers';

describe('requireAuth (DB-backed session validity)', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.auth.mockResolvedValue({ user: { id: 'sys-1', accountType: 'system' } });
    mocks.findSystem.mockResolvedValue({ suspendedAt: null, accountType: 'system' });
  });

  it('rejects when there is no session', async () => {
    mocks.auth.mockResolvedValue(null);
    const res = await requireAuth();
    expect(res.error?.status).toBe(401);
  });

  it('accepts an active account', async () => {
    const res = await requireAuth();
    expect(res).toEqual({ systemId: 'sys-1' });
  });

  it('rejects a suspended account even with a valid JWT', async () => {
    mocks.findSystem.mockResolvedValue({ suspendedAt: new Date(), accountType: 'system' });
    const res = await requireAuth();
    expect(res.error?.status).toBe(403);
  });

  it('rejects when the account row no longer exists', async () => {
    mocks.findSystem.mockResolvedValue(undefined);
    const res = await requireAuth();
    expect(res.error?.status).toBe(401);
  });

  it('requireSystemAuth gates on the DB accountType, not the stale JWT', async () => {
    // JWT says system, DB says singlet (downgraded after login) -> 403.
    mocks.findSystem.mockResolvedValue({ suspendedAt: null, accountType: 'singlet' });
    const denied = await requireSystemAuth();
    expect(denied.error?.status).toBe(403);

    // JWT says singlet (stale), DB says system -> allowed.
    mocks.auth.mockResolvedValue({ user: { id: 'sys-1', accountType: 'singlet' } });
    mocks.findSystem.mockResolvedValue({ suspendedAt: null, accountType: 'system' });
    const allowed = await requireSystemAuth();
    expect(allowed).toEqual({ systemId: 'sys-1' });
  });

  it('requireSystemAuth rejects suspended accounts', async () => {
    mocks.findSystem.mockResolvedValue({ suspendedAt: new Date(), accountType: 'system' });
    const res = await requireSystemAuth();
    expect(res.error?.status).toBe(403);
  });
});

it('refuses a stale continuity tab after a system switch', async () => {
  mocks.auth.mockResolvedValue({ user: { id: 'system_b' } });
  mocks.findSystem.mockResolvedValue({ suspendedAt: null });
  const res = await requireAuth(new Request('https://solara.local/api/notes', { headers: { 'X-Solara-System': 'system_a' } }));
  expect(res.error?.status).toBe(403);
});

it('refuses a stale system-only tab even when the new session is also a system', async () => {
  mocks.auth.mockResolvedValue({ user: { id: 'new' } });
  mocks.findSystem.mockResolvedValue({ suspendedAt: null, accountType: 'system' });
  const request = new Request('https://solara.local/api/continuity', { headers: { 'X-Solara-System': 'old' } });
  expect((await requireSystemAuth(request)).error?.status).toBe(403);
});
