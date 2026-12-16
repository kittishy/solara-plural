import { describe, expect, it } from "vitest";
import {
  dayLabel,
  formatLongDate,
  formatShortDate,
  isIsoDate,
  normalizeIsoDate,
  todayIso,
} from "../continuity-format";

describe("isIsoDate", () => {
  it("accepts real calendar dates in ISO form", () => {
    expect(isIsoDate("2026-03-12")).toBe(true);
    expect(isIsoDate("2024-02-29")).toBe(true);
  });

  it("rejects impossible, unpadded and non-date values", () => {
    expect(isIsoDate("2026-02-30")).toBe(false);
    expect(isIsoDate("2026-3-2")).toBe(false);
    expect(isIsoDate("12/03/2026")).toBe(false);
    expect(isIsoDate("")).toBe(false);
  });
});

describe("normalizeIsoDate", () => {
  it("returns the date only when it is valid", () => {
    expect(normalizeIsoDate(" 2026-03-12 ")).toBe("2026-03-12");
    expect(normalizeIsoDate("2026-02-30")).toBeNull();
    expect(normalizeIsoDate(null)).toBeNull();
  });
});

describe("formatting", () => {
  it("formats short and long dates in pt-BR without timezone drift", () => {
    expect(formatShortDate("2026-03-12")).toBe("12 mar");
    expect(formatShortDate("2026-03-01")).toBe("1 mar");
    expect(formatLongDate("2026-03-12")).toBe("12 de março de 2026");
    expect(formatShortDate(null)).toBeNull();
    expect(formatLongDate("2026-02-30")).toBeNull();
  });

  it("labels today, tomorrow, yesterday and other days", () => {
    const today = "2026-03-12";
    expect(dayLabel(today, today)).toBe("Hoje");
    expect(dayLabel("2026-03-13", today)).toBe("Amanhã");
    expect(dayLabel("2026-03-11", today)).toBe("Ontem");
    expect(dayLabel("2026-03-20", today)).toBe("20 mar");
    expect(dayLabel("2026-03-12", "2026-03-01")).toBe("12 mar");
  });

  it("derives today from local calendar parts", () => {
    expect(todayIso(new Date(2026, 2, 12, 23, 30))).toBe("2026-03-12");
    expect(todayIso(new Date(2026, 0, 1, 0, 5))).toBe("2026-01-01");
  });
});
