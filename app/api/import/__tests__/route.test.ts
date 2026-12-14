import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  auth: vi.fn(),
  findSystem: vi.fn(),
  inserted: [] as Array<Record<string, unknown>>,
}));

function insertChain() {
  return {
    values: async (values: Record<string, unknown>) => {
      mocks.inserted.push(values);
      return [values];
    },
  };
}

vi.mock('@/lib/auth/config', () => ({ auth: mocks.auth }));
vi.mock('@/lib/rate-limit', () => ({
  consumeDurableRateLimit: async () => ({ allowed: true, retryAfterSeconds: 0 }),
  getClientIp: () => '127.0.0.1',
}));
vi.mock('@/lib/db', () => ({
  db: {
    query: { systems: { findFirst: mocks.findSystem } },
    select: () => ({ from: () => ({ where: async () => [] }) }),
    insert: () => insertChain(),
    update: () => ({ set: () => ({ where: async () => [] }) }),
    transaction: async (cb: (tx: unknown) => unknown) =>
      cb({
        insert: () => insertChain(),
        update: () => ({ set: () => ({ where: async () => [] }) }),
      }),
  },
}));

import { POST } from '../route';

function importRequest(body: unknown) {
  return new Request('https://solara.local/api/import', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
}

describe('POST /api/import sanitization', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.inserted.length = 0;
    mocks.auth.mockResolvedValue({ user: { id: 'sys-1' } });
    mocks.findSystem.mockResolvedValue({ suspendedAt: null, accountType: 'system' });
  });

  it('coerces invalid optional fields instead of crashing mid-import', async () => {
    const res = await POST(importRequest({
      members: [
        {
          name: 'Alex',
          pronouns: 123,
          avatarUrl: 'javascript:alert(1)',
          color: 'not-a-color',
          role: { nested: true },
          notes: 'coherent notes',
          isArchived: true,
        },
        { name: 'Sam' },
      ],
    }));

    expect(res.status).toBe(200);
    expect(mocks.inserted).toHaveLength(2);
    expect(mocks.inserted[0]).toMatchObject({
      name: 'Alex',
      pronouns: null,
      avatarUrl: null,
      color: null,
      role: null,
      notes: 'coherent notes',
      isArchived: 1,
    });
  });

  it('rejects an import far above the member cap', async () => {
    const members = Array.from({ length: 1001 }, (_, i) => ({ name: `Member ${i}` }));
    const res = await POST(importRequest({ members }));

    expect(res.status).toBe(413);
    expect(mocks.inserted).toHaveLength(0);
  });
});
