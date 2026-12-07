import { describe, expect, it } from "vitest";
import { normalizeSearchText } from "../search-text";

describe("search text for lists and the front picker", () => {
  it("matches accents, combining marks, case and pasted whitespace", () => {
    expect(normalizeSearchText("  JÚLIA\t  de  Sá ")).toBe("julia de sa");
    expect(normalizeSearchText("Ju\u0301lia")).toBe("julia");
  });

  it("handles empty optional fields and preserves non-Latin names", () => {
    expect(normalizeSearchText(null)).toBe("");
    expect(normalizeSearchText("星")).toBe("星");
    expect(normalizeSearchText("が")).toBe("が");
  });
});
