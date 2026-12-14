import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  set: vi.fn(),
  auth: vi.fn(),
}));

vi.mock('@/lib/db', () => ({
  db: {
    update: () => ({ set: mocks.set }),
    query: {
      systems: {
        findFirst: async () => ({ suspendedAt: null, accountType: 'system' }),
      },
    },
    transaction: async (cb: (tx: unknown) => unknown) =>
      cb({ update: () => ({ set: mocks.set }) }),
  },
}));
vi.mock('@/lib/auth/config', () => ({ auth: mocks.auth }));
vi.mock('@/lib/member-custom-fields', () => ({
  saveMemberCustomFieldValues: async () => ({}),
}));
vi.mock('next/cache', () => ({ revalidatePath: vi.fn() }));

import { PUT } from '../[id]/route';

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
