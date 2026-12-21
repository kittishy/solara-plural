import { beforeEach, describe, expect, it, vi } from 'vitest';
import { GET as list } from '../route';
import { GET as profile } from '../[friendSystemId]/route';
import { GET as sharing, PATCH, PUT } from '../sharing/[friendSystemId]/route';
import { loadLiveFront } from '@/lib/notifications/front-list-presentation';
import { notifyFriendsAboutFrontChange } from '@/lib/notifications/front-change';

const fixture = vi.hoisted(() => ({
  share: {
    memberId: 'm',
    visibility: 'profile',
    fieldVisibility: '',
    ownerSystemId: 'owner',
    friendSystemId: 'friend',
  },
  notify: vi.fn(),
  save: vi.fn(),
  user: 'friend',
  accountType: 'system',
  blocked: false,
  hasShare: true,
  archived: false,
  friendshipId: 'legacy-pair',
  defaultA: null as string | null,
  defaultB: null as string | null,
  lock: vi.fn(),
  writeDefault: vi.fn(),
  friendMissing: false,
  memberMissing: false,
  remove: vi.fn(),
  upsert: vi.fn(),
}));
vi.mock('next/cache', () => ({ revalidatePath: vi.fn() }));
vi.mock('@/lib/notifications/create-notification', () => ({ createNotification: fixture.notify }));
vi.mock('@/lib/auth/config', () => ({ auth: async () => ({ user: { id: fixture.user } }) }));
vi.mock('@/lib/db', () => {
  const owner = {
    id: 'owner',
    name: 'Home',
    email: 'private@example.invalid',
    get accountType() {
      return fixture.accountType;
    },
  };
  const entry = { id: 'e', systemId: 'owner', memberIds: '["m"]' };
  const member = {
    id: 'm',
    systemId: 'owner',
    name: 'Ana',
    get isArchived() {
      return fixture.archived ? 1 : 0;
    },
    description: 'Private',
    pronouns: 'ela',
    tags: '[]',
  };
  const pair = () => ({
    id: fixture.friendshipId,
    systemAId: 'owner',
    systemBId: 'friend',
    defaultShareA: fixture.defaultA,
    defaultShareB: fixture.defaultB,
  });
  const db = {
    query: {
      systemFriendships: {
        findFirst: async () => fixture.friendMissing ? undefined : pair(),
        findMany: async () => fixture.friendMissing ? [] : [pair()],
      },
      systemBlocks: {
        findFirst: async () => (fixture.blocked ? {} : null),
        findMany: async () =>
          fixture.blocked ? [{ blockerSystemId: 'owner', blockedSystemId: 'friend' }] : [],
      },
      systems: { findFirst: async () => owner, findMany: async () => [owner] },
      systemFriendRequests: { findMany: async () => [] },
      systemFriendMemberShares: { findMany: async () => (fixture.hasShare ? [fixture.share] : []) },
      members: { findMany: async () => [member], findFirst: async () => fixture.memberMissing ? undefined : member },
      frontEntries: { findFirst: async () => entry, findMany: async () => [entry] },
    },
    transaction: async (fn: (tx: unknown) => unknown) => fn(db),
    select: () => ({
      from: () => ({ where: () => ({
        for: async (mode: string) => {
          fixture.lock(mode);
          return fixture.friendMissing ? [] : [pair()];
        },
      }) }),
    }),
    update: () => ({
      set: (fields: unknown) => ({ where: () => fixture.writeDefault(fields) }),
    }),
    delete: () => ({ where: fixture.remove }),
    insert: () => ({
      values: (value: unknown) => {
        fixture.save(value);
        return { onConflictDoUpdate: fixture.upsert };
      },
    }),
  };
  return { db };
});

const params = (friendSystemId: string) => ({ params: Promise.resolve({ friendSystemId }) });
const req = (body: object = {}) =>
  new Request('http://localhost/', { method: 'POST', body: JSON.stringify(body) });
const expired = JSON.stringify({ expiresAt: '2001-01-01T00:00:00.000Z' });
describe('temporary member sharing', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    fixture.user = 'friend';
    fixture.share.fieldVisibility = expired;
    fixture.accountType = 'system';
    fixture.blocked = false;
    fixture.archived = false;
    fixture.hasShare = true;
    fixture.friendshipId = 'legacy-pair';
    fixture.defaultA = null;
    fixture.defaultB = null;
    fixture.friendMissing = false;
    fixture.memberMissing = false;
    fixture.share.visibility = 'profile';
  });
  it('reports a permanent full default and marks only missing rows as inherited', async () => {
    fixture.user = 'owner';
    fixture.hasShare = false;
    const view = (await (await sharing(req(), params('friend')))!.json()).data;
    expect(view.defaultShare).toMatchObject({ visibility: 'full', fieldVisibility: { notes: false, role: true } });
    expect(view.members[0]).toMatchObject({ visibility: 'full', inherited: true });
    expect(view.frontIds).toEqual(['m']);
  });
  it.each(['private', 'essential', 'profile', 'full'])('saves %s as a permanent directional default without touching exceptions', async preset => {
    fixture.user = 'owner';
    const response = await PUT(req({ scope: 'default', preset }), params('friend'));
    expect(response.status).toBe(200);
    expect(fixture.lock).toHaveBeenCalledWith('update');
    expect(fixture.writeDefault).toHaveBeenCalledExactlyOnceWith({ defaultShareA: expect.any(String) });
    fixture.defaultA = fixture.writeDefault.mock.calls[0][0].defaultShareA;
    const view = (await (await sharing(req(), params('friend')))!.json()).data;
    const expected = preset === 'private' ? 'hidden' : preset === 'essential' ? 'profile' : preset;
    expect(view.defaultShare.visibility).toBe(expected);
    expect(view.defaultShare.fieldVisibility.description).toBe(preset === 'profile' || preset === 'full');
    expect(view.members[0]).toMatchObject({ inherited: false, visibility: 'hidden' });
    expect(view.preview).toEqual([]);
    expect(view.frontIds).toEqual([]);
    expect(fixture.remove).not.toHaveBeenCalled();
    expect(fixture.save).not.toHaveBeenCalled();
  });
  it('saves custom fields for the opposite direction and previews them on inherited members', async () => {
    const response = await PUT(req({ scope: 'default', visibility: 'profile', fieldVisibility: { pronouns: true }, durationHours: null }), params('owner'));
    expect(response.status).toBe(200);
    expect(fixture.writeDefault).toHaveBeenCalledExactlyOnceWith({ defaultShareB: expect.any(String) });
    fixture.defaultB = fixture.writeDefault.mock.calls[0][0].defaultShareB;
    fixture.hasShare = false;
    const view = (await (await sharing(req(), params('owner')))!.json()).data;
    expect(view.members[0]).toMatchObject({ inherited: true, visibility: 'profile', expiresAt: null });
    expect(view.preview[0]).toMatchObject({ pronouns: 'ela', description: null });
    expect(view.defaultShare.fieldVisibility).toMatchObject({ pronouns: true, role: false, notes: false });
  });
  it('keeps explicit hidden and expired exceptions until that member is reset', async () => {
    fixture.user = 'owner';
    fixture.share.visibility = 'hidden';
    fixture.share.fieldVisibility = JSON.stringify({ pronouns: false });
    const view = (await (await sharing(req(), params('friend')))!.json()).data;
    expect(view.members[0]).toMatchObject({ inherited: false, visibility: 'hidden' });
    const result = await PUT(req({ memberId: 'm', inherit: true }), params('friend'));
    expect(result.status).toBe(200);
    expect((await result.json()).data).toMatchObject({ inherited: true, visibility: 'full' });
    expect(fixture.remove).toHaveBeenCalledOnce();
    expect(fixture.writeDefault).not.toHaveBeenCalled();
    expect(fixture.save).not.toHaveBeenCalled();
  });
  it('never lets a reset delete another owner’s exception or access a blocked or absent friendship', async () => {
    fixture.user = 'owner';
    fixture.memberMissing = true;
    expect((await PUT(req({ memberId: 'foreign', inherit: true }), params('friend'))).status).toBe(404);
    fixture.blocked = true;
    expect((await PUT(req({ scope: 'default', preset: 'full' }), params('friend'))).status).toBe(403);
    fixture.blocked = false;
    fixture.friendMissing = true;
    expect((await PUT(req({ scope: 'default', preset: 'full' }), params('friend'))).status).toBe(404);
    expect(fixture.remove).not.toHaveBeenCalled();
    expect(fixture.writeDefault).not.toHaveBeenCalled();
  });
  it('rejects ambiguous defaults and resets, including scopes accidentally sent to the bulk endpoint', async () => {
    fixture.user = 'owner';
    for (const body of [
      { scope: 'default', preset: 'full', durationHours: 24 },
      { scope: 'default', preset: 'full', memberId: 'm' },
      { scope: 'default', visibility: 'profile', fieldVisibility: { pronouns: true, tags: 'yes' } },
      { scope: 'default', visibility: 'profile', fieldVisibility: { pronouns: true, expiresAt: 'soon' } },
      { scope: 'default', preset: 'unknown' },
      { scope: 'bad', memberId: 'm', preset: 'full' },
      { memberId: 'm', inherit: true, preset: 'full' },
      { memberId: 'm', inherit: false, preset: 'full' },
    ]) expect((await PUT(req(body), params('friend'))).status).toBe(400);
    expect((await PATCH(req({ scope: 'default', preset: 'full' }), params('friend'))).status).toBe(400);
    expect(fixture.remove).not.toHaveBeenCalled();
    expect(fixture.writeDefault).not.toHaveBeenCalled();
    expect(fixture.save).not.toHaveBeenCalled();
  });
  it('defaults to the full public profile for new friendships and aligns the list, detail and owner preview', async () => {
    fixture.hasShare = false;
    fixture.friendshipId = 'new-pair';
    const details = (await (await profile(req(), params('owner'))).json()).data;
    const index = (await (await list()).json()).data.friends[0];
    expect(details.sharedMembers).toMatchObject([
      { name: 'Ana', description: 'Private', pronouns: 'ela', visibility: 'full', expiresAt: null },
    ]);
    expect(details.sharedMembers[0]).not.toHaveProperty('notes');
    expect(details.currentFront.members[0].id).toBe('m');
    expect(index.sharedMembers).toEqual(details.sharedMembers);
    fixture.user = 'owner';
    const preview = (await (await sharing(req(), params('friend')))!.json()).data;
    expect(preview.preview).toEqual(details.sharedMembers);
    expect(preview.members[0].visibility).toBe('full');
    expect(fixture.save).not.toHaveBeenCalled();
  });
  it.each(['expired', 'archived', 'hidden', 'malformed'])(
    'keeps %s members out of the new default',
    async (reason) => {
      fixture.friendshipId = 'new-pair';
      fixture.archived = reason === 'archived';
      fixture.hasShare = !fixture.archived;
      if (reason === 'hidden') fixture.share.visibility = 'hidden';
      if (reason !== 'expired')
        fixture.share.fieldVisibility = reason === 'malformed' ? '{' : JSON.stringify({ description: true });
      const details = (await (await profile(req(), params('owner'))).json()).data;
      const index = (await (await list()).json()).data.friends[0];
      expect(details.sharedMembers).toEqual([]);
      expect(index.sharedMembers).toEqual([]);
      expect(details.currentFront).toBeNull();
    },
  );
  it('includes legacy absent grants without changing any stored permissions', async () => {
    fixture.hasShare = false;
    const details = await (await profile(req(), params('owner'))).json();
    expect(details.data.sharedMembers).toMatchObject([{ name: 'Ana', visibility: 'full', expiresAt: null }]);
    fixture.user = 'owner';
    const preview = await (await sharing(req(), params('friend')))!.json();
    expect(preview.data.preview).toEqual(details.data.sharedMembers);
    expect(fixture.save).not.toHaveBeenCalled();
  });
  for (const handler of [PUT, PATCH]) {
    it(handler.name + ' persists a hidden choice in place, without deleting any permissions', async () => {
      fixture.user = 'owner';
      const res = await handler(req({ preset: 'private', memberId: 'm' }), params('friend'));
      expect(res?.ok).toBe(true);
      expect(fixture.remove).not.toHaveBeenCalled();
      expect([fixture.save.mock.calls[0][0]].flat()[0]).toMatchObject({
        visibility: 'hidden',
        ownerSystemId: 'owner',
        friendSystemId: 'friend',
        memberId: 'm',
      });
      expect(fixture.upsert).toHaveBeenCalledWith(
        expect.objectContaining({ set: expect.objectContaining({ visibility: 'hidden' }) }),
      );
    });
  }
  it('prevents a stale tab from granting access under a different signed-in account', async () => {
    fixture.user = 'owner';
    const request = req({ memberId: 'm', preset: 'full' });
    request.headers.set('X-Solara-System', 'other');
    expect((await PUT(request, params('friend')))?.status).toBe(403);
    expect(fixture.save).not.toHaveBeenCalled();
  });
  it('includes the viewer for cache isolation without exposing account secrets', async () => {
    const details = await (await profile(req(), params('owner'))).json();
    expect(details.data.viewerId).toBe('friend');
    expect(details.data).not.toHaveProperty('email');
    fixture.user = 'owner';
    const preview = await (await sharing(req(), params('friend')))!.json();
    expect(preview.data.ownerId).toBe('owner');
  });
  it('excludes expired names in both profile reads and live delivery', async () => {
    const details = await (await profile(req(), params('owner'))).json();
    expect(details.data.sharedMembers).toEqual([]);
    expect(details.data.currentFront).toBeNull();
    const all = await (await list()).json();
    expect(all.data.friends[0].sharedMembers).toEqual([]);
    expect(all.data.friends[0].currentFront).toBeNull();
    expect((await loadLiveFront('friend', 'owner'))?.visibleNames).toEqual([]);
  });
  it('avoids expired names in switch notifications', async () => {
    await notifyFriendsAboutFrontChange({
      systemId: 'owner',
      memberIds: ['m'],
      event: 'started',
      entryId: 'e',
    });
    expect(JSON.stringify(fixture.notify.mock.calls)).not.toContain('Ana');
  });
  it('returns the same filtered members to the owner preview and the friend', async () => {
    fixture.share.fieldVisibility = JSON.stringify({ description: false, pronouns: true });
    const all = await (await list()).json();
    fixture.user = 'owner';
    const preview = await (await sharing(req(), params('friend')))!.json();
    expect(preview.data.preview).toEqual(all.data.friends[0].sharedMembers);
    expect(preview.data.preview[0].description).toBeNull();
    expect(preview.data.preview[0].pronouns).toBe('ela');
  });
  it('does not expose a former system’s members or front after a switch to singlet', async () => {
    fixture.share.fieldVisibility = JSON.stringify({ pronouns: true });
    fixture.accountType = 'singlet';
    const view = await (await profile(req(), params('owner'))).json();
    const index = await (await list()).json();
    for (const record of [view.data, index.data.friends[0]]) {
      expect(record.sharedMembers).toEqual([]);
      expect(record.currentFront).toBeNull();
    }
  });
  it('hides a blocked friendship even if an obsolete friendship row remains', async () => {
    fixture.blocked = true;
    expect((await profile(req(), params('owner'))).status).toBe(403);
    expect((await (await list()).json()).data.friends).toEqual([]);
  });
  it('allows one selected set of fields for the current members of one friendship', async () => {
    fixture.user = 'owner';
    const response = await PATCH(
      req({ visibility: 'profile', fieldVisibility: { color: true } }),
      params('friend'),
    );
    expect(response?.status).toBe(200);
    const row = fixture.save.mock.calls[0][0][0];
    expect(row).toMatchObject({ ownerSystemId: 'owner', friendSystemId: 'friend', memberId: 'm' });
    expect(JSON.parse(row.fieldVisibility)).toEqual({
      color: true,
      pronouns: false,
      description: false,
      avatarUrl: false,
      role: false,
      tags: false,
      notes: false,
    });
  });
  it('never enables extra fields when a user shares only pronouns', async () => {
    fixture.user = 'owner';
    await PUT(
      req({ memberId: 'm', visibility: 'profile', fieldVisibility: { pronouns: true } }),
      params('friend'),
    );
    const stored = JSON.parse([fixture.save.mock.calls[0][0]].flat()[0].fieldVisibility);
    expect(stored).toMatchObject({
      pronouns: true,
      avatarUrl: false,
      description: false,
      role: false,
      tags: false,
      color: false,
      notes: false,
    });
  });
  for (const handler of [sharing, PUT, PATCH]) {
    it('denies singlet sharing with ' + handler.name, async () => {
      fixture.user = 'owner';
      fixture.accountType = 'singlet';
      expect((await handler(req({ preset: 'full', memberId: 'm' }), params('friend')))?.status).toBe(403);
      expect(fixture.save).not.toHaveBeenCalled();
    });
  }
  for (const handler of [PATCH, PUT]) {
    it(handler.name + ' enforces a server duration and serializes the essential preset', async () => {
      fixture.user = 'owner';
      expect(
        (await handler(req({ visibility: 'profile', memberId: 'm', durationHours: 0 }), params('friend')))!
          .status,
      ).toBe(400);
      const response = await handler(
        req({ preset: 'essential', memberId: 'm', durationHours: 1 }),
        params('friend'),
      );
      expect(response?.ok).toBe(true);
      const fields = JSON.parse([fixture.save.mock.calls[0][0]].flat()[0].fieldVisibility);
      expect(fields.description).toBe(false);
      expect(Date.parse(fields.expiresAt) - Date.now()).toBeCloseTo(3600000, -3);
    });
  }
});
