import { expect, it, vi } from "vitest";
import DashboardPage from "../page";
import { requireSystemAccount } from "@/lib/auth/session";

const state = vi.hoisted(() => ({
  lookup: vi.fn(),
  select: vi.fn(),
}));
vi.mock("@/lib/db", () => ({ db: { query: { systems: { findFirst: state.lookup } }, select: state.select } }));
vi.mock("@/lib/auth/config", () => ({
  auth: async () => ({ user: { id: "abc", accountType: "system" } }),
}));
vi.mock("next/navigation", () => ({ redirect: (url: string) => { throw new Error("redirect " + url); } }));
vi.mock("../HomeContent", () => ({ HomeContent: () => null }));
vi.mock("../SingletHome", () => ({ SingletHome: () => null }));

it("does not query members, front or notes when the active account is now a singlet", async () => {
  state.lookup.mockResolvedValue({ accountType: "singlet", name: "Lua" });
  const page = await DashboardPage();
  expect(page.props.name).toBe("Lua");
  expect(state.select).not.toHaveBeenCalled();
  await expect(requireSystemAccount()).rejects.toThrow("redirect /");
});

it("does not resurrect a deleted account from the JWT", async () => {
  state.lookup.mockResolvedValue(null);
  await expect(requireSystemAccount()).rejects.toThrow("redirect /login");
});
