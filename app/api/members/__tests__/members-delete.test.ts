import { beforeEach, describe, expect, it, vi } from "vitest";

const mocks = vi.hoisted(() => ({
  auth: vi.fn(), account: vi.fn(), selected: vi.fn(), remove: vi.fn(), active: vi.fn(),
  update: vi.fn(), lock: vi.fn(),
}));
vi.mock("@/lib/auth/config", () => ({ auth: mocks.auth }));
vi.mock("next/cache", () => ({ revalidatePath: vi.fn() }));
vi.mock("@/lib/db", () => ({
  db: {
    query: { systems: { findFirst: mocks.account } },
    transaction: async (run: (tx: unknown) => unknown) => run({
      execute: mocks.lock,
      select: () => ({ from: () => ({ where: () => ({ for: mocks.selected }) }) }),
      delete: () => ({ where: () => ({ returning: mocks.remove }) }),
      query: { frontEntries: { findFirst: mocks.active } },
      update: () => ({ set: mocks.update }),
    }),
  },
}));

import { DELETE } from "../route";
import { DELETE as removeOne } from "../[id]/route";

const pair = [{ id: "m1", name: "Lua" }, { id: "m2", name: "Sol" }];
function request(members: unknown, system = "sys") {
  return new Request("https://solara.local/api/members", {
    method: "DELETE", headers: system ? { "X-Solara-System": system } : {},
    body: JSON.stringify({ members }),
  });
}

describe("member deletion", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.auth.mockResolvedValue({ user: { id: "sys" } });
    mocks.account.mockResolvedValue({ suspendedAt: null, accountType: "system" });
    mocks.selected.mockResolvedValue(pair);
    mocks.remove.mockResolvedValue(pair);
    mocks.active.mockResolvedValue({
      id: "front", memberIds: '["m1","m2","m3"]',
      memberTiers: '{"m1":"primary","m2":"cofront","m3":"background"}',
    });
    mocks.update.mockReturnValue({ where: vi.fn() });
  });

  it("requires an authenticated system matching the confirmation", async () => {
    expect((await DELETE(request(pair, "other"))).status).toBe(403);
    expect((await DELETE(request(pair, ""))).status).toBe(403);
    mocks.account.mockResolvedValue({ suspendedAt: null, accountType: "singlet" });
    expect((await DELETE(request(pair))).status).toBe(403);
    expect((await removeOne(request(pair), { params: Promise.resolve({ id: "m1" }) })).status).toBe(403);
    mocks.auth.mockResolvedValue(null);
    expect((await DELETE(request(pair))).status).toBe(401);
    expect(mocks.lock).not.toHaveBeenCalled();
  });

  it("rejects empty, malformed, duplicate and oversized confirmations", async () => {
    for (const batch of [[], null, ["m1"], [{ id: "", name: "Lua" }], [pair[0], pair[0]],
      Array.from({ length: 501 }, (_, id) => ({ id: String(id), name: "Lua" }))]) {
      expect((await DELETE(request(batch))).status).toBe(400);
    }
    expect(mocks.lock).not.toHaveBeenCalled();
  });

  it("does not delete any rows if one is missing, outside the system, archived or renamed", async () => {
    mocks.selected.mockResolvedValueOnce([pair[0]]);
    expect((await DELETE(request(pair))).status).toBe(409);
    mocks.selected.mockResolvedValueOnce([pair[0], { ...pair[1], name: "Estrela" }]);
    expect((await DELETE(request(pair))).status).toBe(409);
    expect(mocks.remove).not.toHaveBeenCalled();
    expect(mocks.update).not.toHaveBeenCalled();
  });

  it("deletes a confirmed set once and keeps only the remaining front member and tier", async () => {
    const response = await DELETE(request(pair));
    expect(await response.json()).toMatchObject({ success: true, data: { deleted: 2 } });
    expect(mocks.lock).toHaveBeenCalledOnce();
    expect(mocks.selected).toHaveBeenCalledWith("update");
    expect(mocks.remove).toHaveBeenCalledOnce();
    expect(mocks.update).toHaveBeenCalledWith({ memberIds: '["m3"]', memberTiers: '{"m3":"background"}' });
  });

  it("ends an emptied front, retaining the single deletion contract", async () => {
    mocks.remove.mockResolvedValue([pair[0]]);
    mocks.active.mockResolvedValue({ id: "front", memberIds: '["m1"]' });
    const response = await removeOne(request(pair), { params: Promise.resolve({ id: "m1" }) });
    expect(await response.json()).toMatchObject({ success: true, data: { deleted: true } });
    expect(mocks.update).toHaveBeenCalledWith({ endedAt: expect.any(Date) });
  });
});
