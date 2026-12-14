import { PgDialect } from 'drizzle-orm/pg-core';
import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  findMany: vi.fn(async () => []),
  getSystemId: vi.fn(async () => 'system-a'),
}));

vi.mock('@/lib/db', () => ({
  db: {
    query: {
      notificationPushTokens: { findMany: mocks.findMany },
      systems: { findFirst: async () => ({ suspendedAt: null, accountType: 'system' }) },
    },
  },
}));
vi.mock('@/lib/auth/config', () => ({
  auth: async () => ({ user: { id: await mocks.getSystemId() } }),
}));
vi.mock('@/lib/rate-limit', () => ({
  consumeDurableRateLimit: async () => ({ allowed: true }),
}));

import { POST } from '../route';

function request(body: unknown) {
  return new Request('https://solara.local/api/notifications/test', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
}

describe('notification self-test targeting', () => {
  beforeEach(() => vi.clearAllMocks());

  it('requires this device before querying subscriptions', async () => {
    const response = await POST(request({}));
    expect(response.status).toBe(400);
    expect(mocks.findMany).not.toHaveBeenCalled();
  });

  it('limits delivery to the current system and selected device', async () => {
    mocks.findMany.mockImplementationOnce(async (...args: unknown[]) => {
      const options = args[0] as { where: Parameters<PgDialect['sqlToQuery']>[0] };
      const filter = new PgDialect().sqlToQuery(options.where);
      expect(filter.sql).toContain('"notification_push_tokens"."revoked_at" is null');
      expect(filter.params).toEqual(['system-a', 'device-a']);
      return [];
    });

    const response = await POST(request({ deviceId: 'device-a' }));
    expect(response.status).toBe(409);
    expect(mocks.findMany).toHaveBeenCalledOnce();
  });
});
