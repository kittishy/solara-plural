import { beforeEach, describe, expect, it, vi } from 'vitest';
import { GET as list } from '../route';
import { GET as profile } from '../[friendSystemId]/route';
import { GET as sharing, PATCH, PUT } from '../sharing/[friendSystemId]/route';
import { loadLiveFront } from '@/lib/notifications/front-list-presentation';
import { notifyFriendsAboutFrontChange } from '@/lib/notifications/front-change';

const fixture = vi.hoisted(() => ({
  share: { memberId: 'm', visibility: 'profile', fieldVisibility: '', ownerSystemId: 'owner', friendSystemId: 'friend' },
  notify: vi.fn(), save: vi.fn(), user: 'friend',
}));
vi.mock('next/cache', () => ({ revalidatePath: vi.fn() }));
vi.mock('@/lib/notifications/create-notification', () => ({ createNotification: fixture.notify }));
vi.mock('@/lib/api/helpers', () => ({
  ok: (data: unknown) => Response.json({data}),
  err: (error: string,status=400) => Response.json({error},{status}),
  parseJsonRecord: async (request: Request) => ({data:await request.json()}),
  requireAuth: async () => ({ systemId: fixture.user }),
}));
vi.mock('@/lib/db', () => {
  const owner = { id: 'owner', name: 'Home' };
  const entry = { id: 'e', systemId: 'owner', memberIds: '["m"]' };
  const member = { id: 'm', systemId: 'owner', name: 'Ana', isArchived: 0, description: 'Private', pronouns: 'ela', tags: '[]' };
  const db = {
    query: {
      systemFriendships: { findFirst: async () => ({}), findMany: async () => [{systemAId: 'owner', systemBId: 'friend'}] },
      systemBlocks: { findFirst: async () => null, findMany: async () => [] },
      systems: { findFirst: async () => owner, findMany: async () => [owner] },
      systemFriendRequests: { findMany: async () => [] },
      systemFriendMemberShares: { findMany: async () => [fixture.share] },
      members: { findMany: async () => [member], findFirst: async () => member },
      frontEntries: { findFirst: async () => entry, findMany: async () => [entry] },
    },
    transaction: async (fn: (tx: unknown) => unknown) => fn(db),
    delete: () => ({ where: async () => {} }),
    insert: () => ({ values: (value: unknown) => {
      fixture.save(value);
      return { onConflictDoUpdate: async () => {} };
    }}),
  };
  return { db };
});

const params = (friendSystemId: string) => ({params: Promise.resolve({friendSystemId})});
const req = (body: object = {}) => new Request('http://localhost/', {method: 'POST', body: JSON.stringify(body)});
const expired = JSON.stringify({expiresAt: '2001-01-01T00:00:00.000Z'});
describe('temporary member sharing', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    fixture.user = 'friend';
    fixture.share.fieldVisibility = expired;
  });
  it('excludes expired names in both profile reads and live delivery', async () => {
    const details = await (await profile(req(),params('owner'))).json();
    expect(details.data.sharedMembers).toEqual([]);
    expect(details.data.currentFront).toBeNull();
    const all = await (await list()).json();
    expect(all.data.friends[0].sharedMembers).toEqual([]);
    expect(all.data.friends[0].currentFront).toBeNull();
    expect((await loadLiveFront('friend','owner'))?.visibleNames).toEqual([]);
  });
  it('avoids expired names in switch notifications', async () => {
    await notifyFriendsAboutFrontChange({systemId:'owner',memberIds:['m'],event:'started',entryId:'e'});
    expect(JSON.stringify(fixture.notify.mock.calls)).not.toContain('Ana');
  });
  it('returns the same filtered members to the owner preview and the friend', async () => {
    fixture.share.fieldVisibility = JSON.stringify({description:false,pronouns:true});
    const all = await (await list()).json();
    fixture.user = 'owner';
    const preview = await (await sharing(req(),params('friend')))!.json();
    expect(preview.data.preview).toEqual(all.data.friends[0].sharedMembers);
    expect(preview.data.preview[0].description).toBeNull();
    expect(preview.data.preview[0].pronouns).toBe('ela');
  });
  for (const handler of [PATCH, PUT]) {
    it(handler.name + ' enforces a server duration and serializes the essential preset', async () => {
      fixture.user = 'owner';
      expect((await handler(req({visibility:'profile',memberId:'m',durationHours:0}),params('friend')))!.status).toBe(400);
      const response = await handler(req({preset:'essential',memberId:'m',durationHours:1}),params('friend'));
      expect(response?.ok).toBe(true);
      const fields = JSON.parse([fixture.save.mock.calls[0][0]].flat()[0].fieldVisibility);
      expect(fields.description).toBe(false);
      expect(Date.parse(fields.expiresAt)-Date.now()).toBeCloseTo(3600000,-3);
    });
  }
});
