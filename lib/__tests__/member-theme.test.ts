import { describe, expect, it } from "vitest";
import { frontTheme, memberThemeKey, storeMemberTheme, readMemberThemes } from "@/lib/member-theme";

describe("member appearance", () => {
  const alice = { systemId: "alpha", memberIds: ["alice"] };
  it("only applies to a solo front belonging to the account", async () => {
    const key = await memberThemeKey("alpha", "alice");
    const prefs = { [key]: "dark" as const };
    expect(await frontTheme("alpha", alice, prefs)).toBe("dark");
    for (const front of [null, { ...alice, memberIds: [] }, { ...alice, memberIds: ["bob"] },
      { ...alice, memberIds: ["alice", "bob"] }, { ...alice, systemId: "beta" },
      { ...alice, memberTiers: { alice: "background" } }]) {
      expect(await frontTheme("alpha", front, prefs)).toBeUndefined();
    }
    expect(await frontTheme("beta", { ...alice, systemId: "beta" }, prefs)).toBeUndefined();
  });
  it("uses opaque keys on device and forgets reset preferences", async () => {
    const storage = new Map<string,string>();
    const local = {
      getItem: (key:string) => storage.get(key) ?? null,
      setItem: (key:string, value:string) => storage.set(key, value),
      removeItem: (key:string) => storage.delete(key),
    };
    await storeMemberTheme(local, "alpha", "alice", "light");
    expect(JSON.stringify(Array.from(storage))).not.toMatch(/alice|alpha/);
    expect(await readMemberThemes(local, "beta")).toEqual({});
    expect(await frontTheme("alpha", alice, await readMemberThemes(local,"alpha"))).toBe("light");
    await storeMemberTheme(local, "alpha", "alice", undefined);
    expect(storage.size).toBe(0);
    expect(await readMemberThemes({ getItem: () => "not json" }, "alpha")).toEqual({});
  });
});
