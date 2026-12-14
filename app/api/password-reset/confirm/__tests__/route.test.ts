import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  hash: vi.fn(async () => 'hashed-password'),
  claimRows: vi.fn(() => [] as Array<{ systemId: string }>),
  updateSets: [] as Array<Record<string, unknown>>,
}));

function updateChain(record = true) {
  return {
    set: (values: Record<string, unknown>) => {
      if (record) mocks.updateSets.push(values);
      return {
        where: () => ({
          returning: async () => mocks.claimRows(),
          then: (resolve: (v: unknown) => void) => resolve(undefined),
        }),
      };
    },
  };
}

vi.mock('bcryptjs', () => ({ default: { hash: mocks.hash } }));
vi.mock('@/lib/rate-limit', () => ({
  consumeDurableRateLimit: async () => ({ allowed: true, retryAfterSeconds: 0 }),
  getClientIp: () => '127.0.0.1',
}));
vi.mock('@/lib/auth/config', () => ({ auth: async () => null }));
vi.mock('@/lib/db', () => ({
  db: {
    update: () => updateChain(),
    transaction: async (cb: (tx: unknown) => unknown) =>
      cb({ update: () => updateChain() }),
  },
}));

import { POST } from '../route';

const TOKEN = 't'.repeat(48);
const PASSWORD = 'Xk9!mQ2$vL8#nP4%wZ';

function resetRequest() {
  return new Request('https://solara.local/api/password-reset/confirm', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ token: TOKEN, password: PASSWORD }),
  });
}

describe('POST /api/password-reset/confirm token consumption order', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.updateSets.length = 0;
    mocks.hash.mockResolvedValue('hashed-password');
    mocks.claimRows.mockReturnValue([]);
  });

  it('hashes before touching the token: a hashing failure leaves the token usable', async () => {
    mocks.hash.mockRejectedValue(new Error('bcrypt exploded'));

    await expect(POST(resetRequest())).rejects.toThrow('bcrypt exploded');
    expect(mocks.updateSets).toHaveLength(0);
  });

  it('returns INVALID_TOKEN without touching the password when the claim loses', async () => {
    const res = await POST(resetRequest());

    expect(res.status).toBe(400);
    // Only the claim UPDATE ran; no systems.passwordHash write.
    expect(mocks.updateSets).toHaveLength(1);
    expect(mocks.updateSets[0]).toMatchObject({ usedAt: expect.any(Date) });
  });

  it('changes the password inside the same transaction as the claim', async () => {
    mocks.claimRows.mockReturnValue([{ systemId: 'sys-1' }]);

    const res = await POST(resetRequest());

    expect(res.status).toBe(200);
    // claim + password update + invalidate sibling tokens
    expect(mocks.updateSets.length).toBeGreaterThanOrEqual(3);
    expect(mocks.updateSets.some((set) => 'passwordHash' in set)).toBe(true);
  });
});
