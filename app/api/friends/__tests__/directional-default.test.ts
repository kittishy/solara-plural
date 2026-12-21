import { beforeEach, expect, it, vi } from 'vitest';
import { GET as list } from '../route';
import { GET as profile } from '../[friendSystemId]/route';
import { GET as exportData } from '@/app/api/export/route';
import { systemFriendships, systems } from '@/lib/db/schema';
import { serializeFriendDefault, friendSharePresets } from '@/lib/friend-visibility';

const state = vi.hoisted(() => ({
  pair: { id: 'pair', systemAId: 'sender', systemBId: 'viewer',
    defaultShareA: null as string | null, defaultShareB: null as string | null },
}));
vi.mock('@/lib/auth/config', () => ({ auth: async () => ({ user: { id: 'viewer' } }) }));
vi.mock('@/lib/notifications/create-notification', () => ({ createNotification: vi.fn() }));
vi.mock('next/cache', () => ({ revalidatePath: vi.fn() }));
vi.mock('@/lib/db', () => {
  const sender = { id: 'sender', accountType: 'system', name: 'Sol' };
  const member = { id: 'm', name: 'Lua', pronouns: 'ela', description: 'Private', systemId: 'sender' };
  const empty = { findMany: async () => [], findFirst: async () => null };
  return { db: {
    query: {
      systems: { findFirst: async () => sender, findMany: async () => [sender] },
      systemFriendships: { findFirst: async () => state.pair, findMany: async () => [state.pair] },
      systemBlocks: empty, systemFriendRequests: empty, systemFriendMemberShares: empty,
      members: { findMany: async () => [member] },
      frontEntries: empty,
    },
    select: () => ({ from: (table: unknown) => ({
      where: async () => table === systemFriendships ? [state.pair] : table === systems ? [{ id: 'viewer' }] : [],
    }) }),
  } };
});

beforeEach(() => {
  state.pair.defaultShareA = serializeFriendDefault('profile', friendSharePresets.essential.fieldVisibility);
  state.pair.defaultShareB = null;
});

it('uses the sender default on the friend list and detail without exposing raw settings', async () => {
  const req = new Request('http://localhost/api/friends/sender');
  const detail = await profile(req, { params: Promise.resolve({ friendSystemId: 'sender' }) });
  const index = await list();
  for (const friend of [(await detail.json()).data, (await index.json()).data.friends[0]]) {
    expect(friend.sharedMembers).toMatchObject([{ name: 'Lua', pronouns: 'ela', description: null }]);
    expect(friend).not.toHaveProperty('defaultShareA');
    expect(friend).not.toHaveProperty('defaultShareB');
  }
});

it('exports only the current account’s own sharing preferences', async () => {
  state.pair.defaultShareB = serializeFriendDefault('hidden', friendSharePresets.private.fieldVisibility);
  const exportBody = await (await exportData()).json();
  const [friendship] = exportBody.social.friendships;
  expect(friendship.defaultShare).toBe(state.pair.defaultShareB);
  expect(friendship).not.toHaveProperty('defaultShareA');
  expect(friendship).not.toHaveProperty('defaultShareB');
});
