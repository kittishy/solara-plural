import { expect, it, vi } from 'vitest';
import { POST } from '../route';

const insertValues = vi.hoisted(() => vi.fn());
vi.mock('@/lib/auth/config', () => ({
  auth: async () => ({ user: { id: 'system-test' } }),
}));
vi.mock('@/lib/db', () => ({
  db: {
    select: () => ({ from: () => ({ where: async () => [] }) }),
    insert: () => ({ values: insertValues }),
  },
}));

it.each([
  [{ isArchived: 1 }, 1],
  [{ isArchived: true }, 1],
  [{ isArchived: 0 }, 0],
  [{ isArchived: false }, 0],
  [{}, 0],
  [{ isArchived: 'false' }, 0],
])('imports a new profile with archive flag %j as %i', async (flag, expected) => {
  const response = await POST(new Request('https://solara.local/api/import', {
    method: 'POST',
    body: JSON.stringify({ members: [{ name: 'Ari', ...flag }] }),
  }));
  expect(response.status).toBe(200);
  expect(insertValues).toHaveBeenLastCalledWith(expect.objectContaining({ name: 'Ari', isArchived: expected }));
});
