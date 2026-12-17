import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import { displayTitle } from "../today-i18n";
import Today from "../Today";
import {
  buildTimeline,
  formatLocalDayKey,
  latestOfKind,
  parseCheckin,
  parsePreferences,
} from "../TodayLogic";
import type { PanelProps, RecordItem } from "../types";

const NOW = new Date(2026, 11, 16, 12, 0, 0);

function makeItem(
  overrides: Partial<RecordItem> & Pick<RecordItem, "id" | "kind">,
): RecordItem {
  const base = new Date();
  base.setHours(9, 0, 0, 0);
  return {
    title: overrides.id,
    body: "",
    memberId: null,
    date: formatLocalDayKey(base),
    extra: {},
    createdAt: base.toISOString(),
    updatedAt: base.toISOString(),
    ...overrides,
  };
}

const noop = async () => undefined;

function renderToday(
  items: RecordItem[],
  frontIds: string[] = [],
  overrides: Partial<PanelProps> = {},
) {
  return renderToStaticMarkup(
    createElement(Today, {
      items,
      members: [
        { id: "m1", name: "Ari", color: "#8b5cf6" },
        { id: "m2", name: "Nina", color: null },
      ],
      frontIds,
      create: noop,
      update: noop,
      remove: noop,
      ...overrides,
    }),
  );
}

describe("formatLocalDayKey", () => {
  it("uses the local calendar day instead of UTC", () => {
    expect(formatLocalDayKey(new Date(2026, 11, 16, 23, 30))).toBe("2026-12-16");
    expect(formatLocalDayKey(new Date(2027, 0, 1, 0, 5))).toBe("2027-01-01");
  });

  it("accepts plain dates and rejects invalid values", () => {
    expect(formatLocalDayKey("2026-12-16")).toBe("2026-12-16");
    expect(formatLocalDayKey("2026-12-16T10:00:00")).toBe("2026-12-16");
    expect(formatLocalDayKey("not-a-date")).toBe("");
  });
});

describe("latestOfKind", () => {
  it("picks the newest item of a kind by updatedAt", () => {
    const older = makeItem({
      id: "old",
      kind: "handoff",
      updatedAt: new Date(2026, 11, 15, 10).toISOString(),
    });
    const newer = makeItem({
      id: "new",
      kind: "handoff",
      updatedAt: new Date(2026, 11, 16, 10).toISOString(),
    });
    expect(latestOfKind([older, newer], "handoff")?.id).toBe("new");
  });

  it("returns null when the kind is absent", () => {
    expect(latestOfKind([makeItem({ id: "a", kind: "note" })], "handoff")).toBeNull();
  });
});

describe("parsePreferences", () => {
  it("reads lowStim and noPressure from the newest preferences item", () => {
    const preferences = parsePreferences([
      makeItem({
        id: "prefs",
        kind: "preferences",
        extra: { lowStim: true, noPressure: true },
      }),
    ]);
    expect(preferences.lowStim).toBe(true);
    expect(preferences.noPressure).toBe(true);
    expect(preferences.item?.id).toBe("prefs");
  });

  it("defaults to false and ignores non-boolean values", () => {
    const preferences = parsePreferences([
      makeItem({ id: "prefs", kind: "preferences", extra: { lowStim: "yes" } }),
    ]);
    expect(preferences.lowStim).toBe(false);
    expect(preferences.noPressure).toBe(false);
  });
});

describe("parseCheckin", () => {
  it("normalizes a stored check-in", () => {
    expect(
      parseCheckin(
        makeItem({
          id: "checkin",
          kind: "checkin",
          extra: { energy: "low", mood: "cansado" },
        }),
      ),
    ).toEqual({ energy: "low", mood: "cansado" });
  });

  it("rejects unknown energy values", () => {
    expect(
      parseCheckin(
        makeItem({ id: "checkin", kind: "checkin", extra: { energy: "turbo" } }),
      ),
    ).toBeNull();
  });
});

describe("buildTimeline", () => {
  it("keeps only today's notes, tasks and events and adds the real front", () => {
    const todayNote = makeItem({
      id: "note",
      kind: "note",
      title: "Ligar para a clínica",
      date: "2026-12-16",
      createdAt: new Date(2026, 11, 16, 9, 0).toISOString(),
    });
    const todayEvent = makeItem({
      id: "event",
      kind: "event",
      title: "Terapia",
      date: "2026-12-16",
      createdAt: new Date(2026, 11, 16, 15, 0).toISOString(),
    });
    const yesterdayTask = makeItem({
      id: "task",
      kind: "task",
      title: "Ontem",
      date: "2026-12-15",
      createdAt: new Date(2026, 11, 15, 9, 0).toISOString(),
    });
    const preferences = makeItem({ id: "prefs", kind: "preferences" });

    const timeline = buildTimeline(
      [todayNote, todayEvent, yesterdayTask, preferences],
      ["m1"],
      [{ id: "m1", name: "Ari", color: null }],
      NOW,
    );

    expect(timeline.map((entry) => entry.id)).toEqual([
      "front:m1",
      "note",
      "event",
    ]);
    expect(timeline[0]?.label).toContain("Ari");
    expect(timeline[1]?.kindLabel).toBe("Nota");
  });
});

describe("Today panel", () => {
  it("shows the check-in prompt, handoff and independence disclaimer", () => {
    const html = renderToday(
      [
        makeItem({
          id: "handoff",
          kind: "handoff",
          title: "Onde paramos",
          body: "A consulta ficou para quinta.",
        }),
        makeItem({ id: "note", kind: "note", title: "Comprar pão" }),
      ],
      ["m1"],
    );

    expect(html).toContain("Como você chega hoje?");
    expect(html).toContain("A consulta ficou para quinta.");
    expect(html).toContain("Comprar pão");
    expect(html).toContain("não altera a frente real");
    expect(html).toContain("Ari");
  });

  it("shows only conditional messages for members currently in front", () => {
    const html = renderToday([
      makeItem({ id: "m1-message", kind: "conditional", memberId: "m1", title: "Para Ari" }),
      makeItem({ id: "m2-message", kind: "conditional", memberId: "m2", title: "Para Nina" }),
    ], ["m1"]);
    expect(html).toContain("Para Ari");
    expect(html).not.toContain("Para Nina");
  });

  it("applies low-stimulation and no-pressure preferences", () => {
    const html = renderToday([
      makeItem({
        id: "prefs",
        kind: "preferences",
        extra: { lowStim: true, noPressure: true },
      }),
    ]);

    expect(html).toContain('data-low-stim="true"');
    expect(html).toContain('data-no-pressure="true"');
    expect(html).toContain("Sem pressão");
  });

  it("renders the latest check-in without asking again", () => {
    const html = renderToday([
      makeItem({
        id: "checkin",
        kind: "checkin",
        extra: { energy: "low", mood: "calmo" },
      }),
    ]);

    expect(html).toContain("Energia baixa");
    expect(html).toContain("Calmo");
    expect(html).not.toContain("Como você chega hoje?");
  });
});

const locale = vi.hoisted(() => ({ language: "pt-BR" }));
vi.mock("@/components/providers/LanguageProvider", () => ({useLanguage: () => locale}));

describe("localized Today", () => {
  it.each([
    ["en","How are you today?","Energy","Handoff note"],
    ["es","¿Cómo llegas hoy?","Energía","Mensaje de relevo"],
  ])("localizes controls and generated titles while keeping user text in %s", (language, prompt, energy, handoff) => {
    locale.language = language;
    try {
      const markup = renderToday([
        makeItem({ id:"h", kind:"handoff", title:"Recado de passagem", extra:{ generatedTitle:"handoff" }, body:"Uma frase minha." }),
        makeItem({ id:"k", kind:"handoff", title:"Recado de passagem" }),
      ]);
      expect(markup).toContain(prompt);
      expect(markup).toContain(energy);
      expect(markup).toContain(handoff);
      expect(markup).toContain("Recado de passagem");
      expect(markup).toContain("Uma frase minha.");
      expect(markup).not.toContain("Guardar check-in");
    } finally { locale.language = "pt-BR"; }
  });
});

it("translates only generated draft and check-in titles for older records", () => {
  expect(displayTitle(makeItem({id:"draft:original", kind:"context", title:"Nota rápida"}), "en")).toBe("Quick note");
  expect(displayTitle(makeItem({id:"draft:original", kind:"context", title:"Minha nota"}), "es")).toBe("Minha nota");
  expect(displayTitle(makeItem({id:"old", kind:"checkin", title:"Check-in de hoje"}), "es")).toBe("Registro de hoy");
});

describe("notebook reading order", () => {
  it("puts the current front and the handoff before the check-in and never repeats the message", () => {
    const markup = renderToday([
      makeItem({id:"hand",kind:"handoff",title:"Consulta",body:"Levar os documentos."}),
      makeItem({id:"note",kind:"note",title:"Ler o e-mail"}),
    ], ["m1"]);
    expect(markup.indexOf("Ari")).toBeLessThan(markup.indexOf("Onde paramos"));
    expect(markup.indexOf("Onde paramos")).toBeLessThan(markup.indexOf("Como você chega hoje?"));
    expect(markup.split("Levar os documentos.")).toHaveLength(2);
    expect(markup).not.toContain("Um dia de cada vez");
    expect(markup).toContain("<time");
    expect(markup).toContain('type="radio"');
  });
  it("keeps the energy selector, optional mood, and quiet modes reachable without repeated headings", () => {
    const markup = renderToday([]);
    expect(markup).toContain("<select");
    expect(markup).toContain("Sem pressão");
    expect(markup).toContain("Baixo estímulo");
    expect(markup).toContain("Deixar um recado");
  });
});
