import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  auth: vi.fn(),
  findRequest: vi.fn(),
  findBlock: vi.fn(),
  findSystem: vi.fn(),
  claimRows: vi.fn(() => [] as Array<{ id: string }>),
  insertValues: vi.fn(),
  notify: vi.fn(async (_input: Record<string, unknown>) => ({})),
}));

function updateChain() {
  return {
    set: () => ({
      where: () => ({ returning: async () => mocks.claimRows() }),
    }),
  };
}

function insertChain() {
  return {
    values: (values: unknown) => {
      mocks.insertValues(values);
      return { onConflictDoNothing: async () => [] };
    },
  };
}

vi.mock('@/lib/db', () => ({
  db: {
    query: {
      systemFriendRequests: { findFirst: mocks.findRequest },
      systemBlocks: { findFirst: mocks.findBlock },
      systems: { findFirst: mocks.findSystem },
    },
    update: () => updateChain(),
    insert: () => insertChain(),
    transaction: async (cb: (tx: unknown) => unknown) =>
      cb({ update: () => updateChain(), insert: () => insertChain() }),
  },
}));
vi.mock('@/lib/auth/config', () => ({ auth: mocks.auth }));
vi.mock('@/lib/notifications/create-notification', () => ({
  createNotification: mocks.notify,
}));
vi.mock('next/cache', () => ({ revalidatePath: vi.fn() }));

import { POST } from '../route';

function respond(action: string) {
  return POST(
    new Request('https://solara.local/api/friends/requests/req-1', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ action }),
    }),
    { params: Promise.resolve({ id: 'req-1' }) },
  );
}

describe('POST /api/friends/requests/[id]', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.auth.mockResolvedValue({ user: { id: 'sys-receiver' } });
    mocks.findSystem.mockResolvedValue({
      name: 'Receiver',
      suspendedAt: null,
      accountType: 'system',
    });
    mocks.findRequest.mockResolvedValue({
      id: 'req-1',
      senderSystemId: 'sys-sender',
      receiverSystemId: 'sys-receiver',
      status: 'pending',
    });
    mocks.findBlock.mockResolvedValue(undefined);
  });

  it('does not create a friendship or notify when the claim loses the race', async () => {
    mocks.claimRows.mockReturnValue([]);

    const res = await respond('accept');

    expect(res.status).toBe(409);
    expect(mocks.insertValues).not.toHaveBeenCalled();
    expect(mocks.notify).not.toHaveBeenCalled();
  });

  it('creates the friendship and notifies when the claim wins', async () => {
    mocks.claimRows.mockReturnValue([{ id: 'req-1' }]);

    const res = await respond('accept');

    expect(res.status).toBe(200);
    expect(mocks.insertValues).toHaveBeenCalledTimes(1);
    expect(mocks.notify).toHaveBeenCalledTimes(1);
    expect(mocks.notify.mock.calls[0][0]).toMatchObject({
      recipientSystemId: 'sys-sender',
      type: 'friend_request_accepted',
    });
  });

  it('decline by the claim loser sends no notification', async () => {
    mocks.claimRows.mockReturnValue([]);

    const res = await respond('decline');

    expect(res.status).toBe(409);
    expect(mocks.notify).not.toHaveBeenCalled();
  });
});
