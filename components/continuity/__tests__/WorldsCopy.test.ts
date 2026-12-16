import { it, expect } from "vitest";
import {
  dayLabel,
  formatLongDate,
  formatShortDate,
} from "../continuity-format";
import {
  localizedTime,
  buildOrganizeInput,
  emptyOrganizeDraft,
  validateOrganizeDraft,
  groupInventory,
} from "../organize-helpers";
import { validateMessageDraft, emptyMessageDraft } from "../messages-helpers";
import { memberName } from "../Worlds.helpers";
import { panelCopy } from "../WorldsCopy";

it("uses local calendar days in all three languages", () => {
  expect(formatLongDate("2026-03-12", "es")).toBe("12 de marzo de 2026");
  expect(formatLongDate("2026-03-12", "en")).toBe("March 12, 2026");
  expect(localizedTime("14:30", "en")).toMatch(/2:30\sPM/);
  expect(localizedTime("14:30", "es")).toBe("14:30");
  expect(formatShortDate("2026-03-12", "en")).toBe("Mar 12");
  expect(dayLabel("2026-03-13", "2026-03-12", "es")).toBe("Mañana");
  expect(dayLabel("2026-03-13", "2026-03-12", "en")).toBe("Tomorrow");
});
it("localizes errors, date-based diary defaults and labels, preserving user data", () => {
  const d = { ...emptyOrganizeDraft("diary", "2026-03-12"), body: "Meu dia" };
  expect(buildOrganizeInput("diary", d, "en")).toMatchObject({
    title: "Diary for Mar 12",
    body: "Meu dia",
    extra: { autoDiaryTitle: true },
  });
  expect(
    buildOrganizeInput("diary", { ...d, title: "Meu dia" }, "es").title,
  ).toBe("Meu dia");
  expect(memberName([{ id: "1", name: "Todo o sistema" }], "1", "en")).toBe(
    "Todo o sistema",
  );
  expect(memberName([], null, "es")).toBe("Alguien del sistema");
  expect(groupInventory([], "es")).toEqual([]);
  expect(
    validateOrganizeDraft("event", emptyOrganizeDraft("event"), "en")[0],
  ).toBe("Give this item a name.");
  expect(validateMessageDraft(emptyMessageDraft("poll"), "es")[0]).toBe(
    "Escribe un título para el mensaje.",
  );
  expect(panelCopy("es")("garden")).toBe("Jardín");
  expect(panelCopy("en")("garden")).toBe("Garden");
});
