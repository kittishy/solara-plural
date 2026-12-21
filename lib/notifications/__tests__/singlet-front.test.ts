import { beforeEach, expect, it, vi } from 'vitest';
import { serializeFriendDefault, friendSharePresets } from '@/lib/friend-visibility';
import { loadLiveFront } from '../front-list-presentation';
import { notifyFriendsAboutFrontChange } from '../front-change';

const state = vi.hoisted(() => ({ type: 'singlet', publish: vi.fn(), blocker: '', pairId: 'friends', active: false, fallback: null as string | null }));
vi.mock('../create-notification', () => ({ createNotification: state.publish }));
vi.mock('@/lib/db', () => ({
  db: { query: {
    systems: { findFirst: async () => ({ name: 'Sol', accountType: state.type }) },
    systemFriendships: {
      findFirst: async () => ({ id: state.pairId, systemAId: 'owner', systemBId: 'friend', defaultShareA: state.fallback, defaultShareB: null }),
      findMany: async () => [{ id: state.pairId, systemAId: 'owner', systemBId: 'friend', defaultShareA: state.fallback, defaultShareB: null }],
    },
    systemBlocks: {
      findFirst: async () => state.blocker ? {} : null,
      findMany: async () => state.blocker ? [{
        blockerSystemId: state.blocker,
        blockedSystemId: state.blocker === 'owner' ? 'friend' : 'owner',
      }] : [],
    },
    members: { findMany: async () => [{ id: 'member', name: 'Lua' }] },
    systemFriendMemberShares: { findMany: async () => [] },
    frontEntries: { findFirst: async () => state.active ? { id: 'entry', memberIds: '["member"]' } : null },
  } },
}));

beforeEach(() => {
  state.type = 'singlet';
  state.fallback = null;
  state.active = false;
  state.blocker = '';
  state.publish.mockClear();
});

it('silences old front signals and delayed jobs after a change to singlet', async () => {
  expect(await loadLiveFront('friend', 'owner')).toBeNull();
  await notifyFriendsAboutFrontChange({ systemId: 'owner', memberIds: [], event: 'ended' });
  expect(state.publish).not.toHaveBeenCalled();
  state.type = 'system';
  expect(await loadLiveFront('friend', 'owner')).toMatchObject({ ownerName: 'Sol' });
  await notifyFriendsAboutFrontChange({ systemId: 'owner', memberIds: [], event: 'ended' });
  expect(state.publish).toHaveBeenCalledOnce();
});

it.each(['friend', 'owner'])('applies confirmed defaults until %s blocks the other account', async (blocker) => {
  state.type = 'system';
  state.active = true;
  const send = () => notifyFriendsAboutFrontChange({
    systemId: 'owner', memberIds: ['member'], entryId: 'entry', event: 'started',
  });
  expect((await loadLiveFront('friend', 'owner'))?.visibleNames).toEqual(['Lua']);
  await send();
  expect(state.publish).toHaveBeenCalledWith(expect.objectContaining({ body: 'Lua' }));
  state.blocker = blocker;
  expect(await loadLiveFront('friend', 'owner')).toBeNull();
  await send();
  expect(state.publish).toHaveBeenCalledOnce();
});

it('honors the sender default in both live and queued front signals', async () => {
  state.type = 'system';
  state.active = true;
  state.fallback = serializeFriendDefault('hidden', friendSharePresets.private.fieldVisibility);
  expect((await loadLiveFront('friend', 'owner'))?.visibleNames).toEqual([]);
  await notifyFriendsAboutFrontChange({ systemId: 'owner', memberIds: ['member'], entryId: 'entry', event: 'started' });
  expect(state.publish).toHaveBeenCalledWith(expect.objectContaining({ body: 'Their front changed.' }));
});
