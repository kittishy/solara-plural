import { describe, expect, it } from "vitest";
import { filterMembers, selectedVisible, toggleVisible, sameSelection } from "../selection";

const rows = [{ id: "a", name: "Ária", tags: [] }, { id: "b", name: "Ari", tags: ["Lua"] },
  { id: "c", name: "Sol", role: "Poeta", tags: [] }];
describe("bulk selection in the member list", () => {
  it("selects only the visible names and respects accent-insensitive search", () => {
    const visible = filterMembers(rows, "ari");
    const ids = toggleVisible(new Set(), visible);
    expect(Array.from(ids)).toEqual(["a", "b"]);
    expect(toggleVisible(ids, visible).size).toBe(0);
    expect(selectedVisible(ids, filterMembers(rows, "lua"))).toEqual([rows[1]]);
    expect(selectedVisible(ids, filterMembers(rows, "poeta"))).toEqual([]);
    expect(selectedVisible(ids, [])).toEqual([]);
  });
  it("does not authorize deletion if the reviewed set changes", () => {
    expect(sameSelection(rows, rows)).toBe(true);
    expect(sameSelection([], [])).toBe(false);
    expect(sameSelection(rows, rows.slice(1))).toBe(false);
    expect(sameSelection(rows, rows.map(row => ({ ...row, name: "Different" })))).toBe(false);
  });
});
