import { beforeEach, describe, expect, it, vi } from 'vitest';
import { notificationPushTokens } from '@/lib/db/schema';

type Token = typeof notificationPushTokens.$inferInsert;

const mocks = vi.hoisted(() => ({
  findFirst: vi.fn(async () => undefined),
  findSystem: vi.fn(async () => ({ suspendedAt: null, accountType: 'system' })),
  insert: vi.fn(),
}));

vi.mock('@/lib/db', () => ({
  db: {
    query: {
      notificationPushTokens: { findFirst: mocks.findFirst },
      systems: { findFirst: mocks.findSystem },
    },
    insert: mocks.insert,
  },
}));
vi.mock('@/lib/auth/config', () => ({ auth: async () => ({ user: { id: 'test-system' } }) }));
vi.mock('@/lib/notifications/tokens', () => ({
  encryptPushSubscription: (payload: string) => payload,
  hashPushEndpoint: (endpoint: string) => endpoint,
}));

import { POST as registerBrowser } from '../tokens/route';
import { POST as registerAndroid } from '../native-tokens/route';

const browser = {
  subscription: {
    endpoint: 'https://fcm.googleapis.com/fcm/send/fixture-token',
    keys: { p256dh: 'fixture-key', auth: 'fixture-auth' },
  },
  context: 'standalone',
};
const android = { token: 'fcm-fixture-token-for-tests' };

function request(body: object) {
  return new Request('https://solara.example.test/', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
}

const stored = new Map<string, Token>();

describe.each([
  { name: 'browser', register: registerBrowser, body: browser, platform: 'standalone' },
  { name: 'Android', register: registerAndroid, body: android, platform: 'android-fcm' },
])('$name push registration', ({ name, register, body, platform }) => {
  beforeEach(() => {
    stored.clear();
    vi.clearAllMocks();
    mocks.insert.mockImplementation(() => ({
      values: (token: Token) => {
        function persist(changes?: Partial<Token>) {
          const key = `${token.systemId}:${token.tokenHash}`;
          const existing = stored.get(key);
          if (existing && !changes) throw new Error('duplicate device registration');
          const row = existing ? { ...existing, ...changes } : token;
          stored.set(key, row);
          return [row];
        }
        return {
          returning: async () => persist(),
          onConflictDoUpdate: ({ target, set }: { target: object[]; set: Partial<Token> }) => {
            expect(target).toEqual([notificationPushTokens.systemId, notificationPushTokens.tokenHash]);
            return { returning: async () => persist(set) };
          },
        };
      },
    }));
  });

  it('converges simultaneous registration on one device ID and reactivates the same row', async () => {
    const responses = await Promise.all([register(request(body)), register(request(body))]);
    expect(responses.map((response) => response.status).sort()).toEqual([200, 201]);
    const [first, second] = await Promise.all(responses.map((response) => response.json()));
    expect(first.data.id).toBe(second.data.id);
    expect(stored.size).toBe(1);
    const row = Array.from(stored.values())[0];
    expect(row.platform).toBe(platform);
    if (name === 'Android') expect(second.data.platform).toBe(platform);
    row.revokedAt = new Date('2026-01-01T00:00:00Z');

    const reactivated = await register(request(body));
    expect(reactivated.status).toBe(200);
    expect((await reactivated.json()).data.id).toBe(first.data.id);
    expect(Array.from(stored.values())[0].revokedAt).toBeNull();
  });
});

describe('browser push registration endpoint validation', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    stored.clear();
  });

  it.each([
    'http://fcm.googleapis.com/fcm/send/x',
    'https://evil.example.com/collect',
    'https://127.0.0.1/hook',
    'https://fcm.googleapis.com.evil.com/x',
  ])('rejects endpoint %s', async (endpoint) => {
    const res = await registerBrowser(request({
      subscription: { endpoint, keys: { p256dh: 'fixture-key', auth: 'fixture-auth' } },
      context: 'web',
    }));

    expect(res.status).toBe(400);
    expect(mocks.insert).not.toHaveBeenCalled();
  });

  it('accepts a real Mozilla push endpoint', async () => {
    mocks.insert.mockImplementation(() => ({
      values: (token: Token) => ({
        onConflictDoUpdate: () => ({ returning: async () => [token] }),
        returning: async () => [token],
      }),
    }));

    const res = await registerBrowser(request({
      subscription: {
        endpoint: 'https://updates.push.services.mozilla.com/push/v2/abc',
        keys: { p256dh: 'fixture-key', auth: 'fixture-auth' },
      },
      context: 'web',
    }));

    expect(res.status).toBe(201);
  });
});
