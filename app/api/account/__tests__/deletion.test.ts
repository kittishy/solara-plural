import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  auth: vi.fn(),
  findSystem: vi.fn(),
  updateSet: vi.fn(),
}));

vi.mock('@/lib/auth/config', () => ({ auth: mocks.auth }));
vi.mock('@/lib/db', () => ({
  db: {
    query: { systems: { findFirst: mocks.findSystem } },
    update: () => ({
      set: (values: Record<string, unknown>) => {
        mocks.updateSet(values);
        return {
          where: () => ({
            returning: async () => [{
              id: 'sys-1',
              deletionRequestedAt: null,
              deletionScheduledFor: null,
            }],
          }),
        };
      },
    }),
  },
}));
vi.mock('next/cache', () => ({ revalidatePath: vi.fn() }));

import { POST } from '../deletion/route';

describe('POST /api/account/deletion (cancel)', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.auth.mockResolvedValue({ user: { id: 'sys-1' } });
  });

  it('refuses to cancel once the recovery window has ended', async () => {
    mocks.findSystem.mockResolvedValue({
      id: 'sys-1',
      suspendedAt: null,
      accountType: 'system',
      deletionRequestedAt: new Date('2026-01-01T00:00:00Z'),
      deletionScheduledFor: new Date('2026-01-04T00:00:00Z'),
    });

    const res = await POST();

    expect(res.status).toBe(410);
    expect(mocks.updateSet).not.toHaveBeenCalled();
  });

  it('still cancels inside the recovery window', async () => {
    mocks.findSystem.mockResolvedValue({
      id: 'sys-1',
      suspendedAt: null,
      accountType: 'system',
      deletionRequestedAt: new Date(),
      deletionScheduledFor: new Date(Date.now() + 24 * 60 * 60 * 1000),
    });

    const res = await POST();

    expect(res.status).toBe(200);
    expect(mocks.updateSet).toHaveBeenCalledTimes(1);
  });
});
