import { expect, it, vi } from 'vitest';
import { POST } from '../route';

const { existingRows, insertValues, updateValues } = vi.hoisted(() => ({
  existingRows: vi.fn().mockResolvedValue([]),
  insertValues: vi.fn(),
  updateValues: vi.fn((_values: Record<string, unknown>) => ({ where: async () => undefined })),
}));
vi.mock('@/lib/auth/config', () => ({
  auth: async () => ({ user: { id: 'system-test' } }),
}));
vi.mock('@/lib/db', () => ({
  db: {
    select: () => ({ from: () => ({ where: existingRows }) }),
    insert: () => ({ values: insertValues }),
    update: () => ({ set: updateValues }),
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

it('keeps the local archive status when updating a matched profile', async () => {
  existingRows.mockResolvedValueOnce([{ id: 'member', name: 'Ari', isArchived: 1 }]);
  const response = await POST(new Request('https://solara.local/api/import', {
    method: 'POST',
    body: JSON.stringify({ members: [{ name: 'Ari', isArchived: 0 }] }),
  }));
  expect(response.status).toBe(200);
  expect(updateValues).toHaveBeenCalledOnce();
  expect(updateValues.mock.calls[0][0]).not.toHaveProperty('isArchived');
});
