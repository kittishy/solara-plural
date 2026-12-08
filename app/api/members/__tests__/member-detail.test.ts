import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  set: vi.fn(),
  auth: vi.fn(),
  active: vi.fn(),
}));

vi.mock('@/lib/db', () => ({
  db: {
    update: () => ({ set: mocks.set }),
    transaction: (callback: (tx: object) => unknown) => callback({
      execute: vi.fn(), update: () => ({ set: mocks.set }), query: { frontEntries: { findFirst: mocks.active } },
    }),
  },
}));
vi.mock('@/lib/auth/config', () => ({ auth: mocks.auth }));
vi.mock('@/lib/member-custom-fields', () => ({
  saveMemberCustomFieldValues: async () => ({}),
}));
vi.mock('next/cache', () => ({ revalidatePath: vi.fn() }));

import { PATCH, PUT } from '../[id]/route';

describe('PUT /api/members/[id]', () => {
  beforeEach(() => {
    mocks.auth.mockResolvedValue({ user: { id: 'system-test' } });
    mocks.set.mockImplementation((values: { notes?: string | null }) => ({
      where: () => ({
        returning: async () => [{
          id: 'member-test',
          notes: values.notes === undefined ? 'Imported member note' : values.notes,
        }],
      }),
    }));
  });

  async function updateMember(fields: Record<string, unknown>) {
    return PUT(new Request('https://solara.local/api/members/member-test', {
      method: 'PUT',
      body: JSON.stringify({ name: 'Updated member', ...fields }),
    }), { params: Promise.resolve({ id: 'member-test' }) });
  }

  it('retains the imported member note when the profile editor omits notes', async () => {
    const response = await updateMember({});

    expect(response.status).toBe(200);
    expect(await response.json()).toMatchObject({
      success: true,
      data: { notes: 'Imported member note' },
    });
  });

  it('clears the member note when an API caller explicitly provides null', async () => {
    const response = await updateMember({ notes: null });

    expect(response.status).toBe(200);
    expect(await response.json()).toMatchObject({
      success: true,
      data: { notes: null },
    });
  });
});

describe('PATCH member archive state', () => {
  const params = { params: Promise.resolve({ id: 'member-test' }) };
  const patch = (isArchived: unknown) => PATCH(new Request('https://solara.local/api/members/member-test', {
    method: 'PATCH', body: JSON.stringify({ isArchived }),
  }), params);

  beforeEach(() => {
    vi.clearAllMocks();
    mocks.auth.mockResolvedValue({ user: { id: 'system-test' } });
    mocks.set.mockImplementation((values: { isArchived: number }) => ({
      where: () => ({ returning: async () => [{ id: 'member-test', ...values }] }),
    }));
  });

  it.each([true, false])('updates only the flag and timestamp for archive=%s', async (flag) => {
    expect((await patch(flag)).status).toBe(200);
    expect(mocks.set).toHaveBeenCalledWith({ isArchived: Number(flag), updatedAt: expect.any(Date) });
  });

  it('rejects non-booleans before writing', async () => {
    expect((await patch('false')).status).toBe(400);
    expect(mocks.set).not.toHaveBeenCalled();
  });

  it('requires authentication', async () => {
    mocks.auth.mockResolvedValue(null);
    expect((await patch(true)).status).toBe(401);
    expect(mocks.set).not.toHaveBeenCalled();
  });

  it('returns 404 when there is no owned member', async () => {
    mocks.set.mockReturnValue({ where: () => ({ returning: async () => [] }) });
    expect((await patch(true)).status).toBe(404);
  });

  it('keeps members in the current front active', async () => {
    mocks.active.mockResolvedValueOnce({ memberIds: JSON.stringify(['member-test']) });
    expect((await patch(true)).status).toBe(409);
    expect(mocks.set).not.toHaveBeenCalled();
  });
});
