import { expect, it, vi } from 'vitest';
import { PgDialect } from 'drizzle-orm/pg-core';
import { PATCH } from '../[id]/route';

const where = vi.hoisted(() => vi.fn().mockReturnValue({ returning: async () => [] }));
vi.mock('@/lib/auth/config', () => ({ auth: async () => ({ user: { id: 'recipient' } }) }));
vi.mock('@/lib/db', () => ({
  db: {
    query: { systems: { findFirst: async () => ({ accountType: 'singlet' }) } },
    update: () => ({ set: () => ({ where }) }),
  },
}));

it('excludes old front notifications from inbox mutations as well as reads', async () => {
  await PATCH(new Request('https://solara.local/api/notifications/legacy', { method: 'PATCH', body: '{}' }),
    { params: Promise.resolve({ id: 'legacy' }) });
  const [filter] = where.mock.calls[0];
  const query = new PgDialect().sqlToQuery(filter);
  expect(query.params).toContain('recipient');
  expect(query.params).toContain('friend_front_changed');
  expect(query.sql).toMatch(/"type" (<>|!=)/);
});
