import { describe, expect, it } from "vitest";
import {
  availableYears,
  buildConstellation,
  buildYearSummary,
  capsuleRevealAt,
  capsuleState,
  extraStringArray,
  flowerColor,
  flowerKind,
  formatDateBr,
  formatDateLong,
  getItemYear,
  linkHostname,
  memberName,
  orderMembersByFront,
  parseHistory,
  plantLayout,
  safeExternalHref,
  serializeHistory,
  themeById,
  themeForItem,
} from "./Worlds.helpers";
import type { RecordItem } from "./types";

function makeItem(overrides: Partial<RecordItem> = {}): RecordItem {
  return {
    id: "item-1",
    kind: "memory",
    title: "Uma memória",
    body: "",
    memberId: null,
    date: null,
    extra: {},
    createdAt: "2026-01-01T00:00:00.000Z",
    updatedAt: "2026-01-01T00:00:00.000Z",
    ...overrides,
  };
}

describe("safeExternalHref", () => {
  it("accepts only absolute http(s) links", () => {
    expect(safeExternalHref("https://example.com/album")).toBe(
      "https://example.com/album",
    );
    expect(safeExternalHref("http://example.com")).toBe("http://example.com/");
    expect(safeExternalHref("  https://example.com  ")).toBe(
      "https://example.com/",
    );
  });

  it("rejects scripts, data URLs, relative paths, credentials and garbage", () => {
    expect(safeExternalHref("javascript:alert(1)")).toBeNull();
    expect(safeExternalHref("data:text/html,<b>oi</b>")).toBeNull();
    expect(safeExternalHref("example.com/album")).toBeNull();
    expect(safeExternalHref("mailto:alguem@example.com")).toBeNull();
    expect(safeExternalHref("https://user:senha@example.com")).toBeNull();
    expect(safeExternalHref("")).toBeNull();
    expect(safeExternalHref(null)).toBeNull();
    expect(safeExternalHref(42)).toBeNull();
  });

  it("extracts a readable hostname", () => {
    expect(linkHostname("https://www.example.com/album/1")).toBe(
      "www.example.com",
    );
    expect(linkHostname("não é um link")).toBe("");
  });
});

describe("date formatting", () => {
  it("formats date-only and datetime values in pt-BR", () => {
    expect(formatDateBr("2027-03-12")).toBe("12/03/2027");
    expect(formatDateBr("2027-03-12T23:10:00.000Z")).toBe("12/03/2027");
    expect(formatDateLong("2027-03-12")).toBe("12 de março de 2027");
    expect(formatDateLong("2024-12-01T10:00:00.000Z")).toBe(
      "1 de dezembro de 2024",
    );
  });

  it("returns null for invalid dates", () => {
    expect(formatDateBr("")).toBeNull();
    expect(formatDateBr("ontem")).toBeNull();
    expect(formatDateLong("2027-13-40")).toBeNull();
  });
});

describe("identity history", () => {
  it("parses pipe-separated lines", () => {
    const entries = parseHistory(
      "2024 | Escolhi meu nome | Foi um alívio\n2025 | Primeira vez na frente\n\n2023 | Antes de tudo",
    );
    expect(entries).toEqual([
      { when: "2024", title: "Escolhi meu nome", body: "Foi um alívio" },
      { when: "2025", title: "Primeira vez na frente", body: "" },
      { when: "2023", title: "Antes de tudo", body: "" },
    ]);
  });

  it("accepts stored object arrays and drops empty entries", () => {
    expect(
      parseHistory([
        { when: "2022", title: "Entrei no sistema", body: "Com calma" },
        { title: "  " },
        "2021 | Primeiro registro",
      ]),
    ).toEqual([
      { when: "2022", title: "Entrei no sistema", body: "Com calma" },
      { when: "2021", title: "Primeiro registro", body: "" },
    ]);
  });

  it("serializes back to an editable text block", () => {
    const entries = [
      { when: "2024", title: "Escolhi meu nome", body: "Foi um alívio" },
      { when: "2025", title: "Primeira vez na frente", body: "" },
      { when: "", title: "Um começo", body: "" },
    ];
    expect(serializeHistory(entries)).toBe(
      "2024 | Escolhi meu nome | Foi um alívio\n2025 | Primeira vez na frente\nUm começo",
    );
    expect(parseHistory(serializeHistory(entries))).toEqual(entries);
  });
});

describe("time capsules", () => {
  it("treats the reveal date as the start of that day (UTC)", () => {
    const capsule = makeItem({ kind: "capsule", date: "2027-01-10" });
    const revealAt = capsuleRevealAt(capsule);
    expect(revealAt).toBe(Date.UTC(2027, 0, 10));
    expect(capsuleState(capsule, Date.UTC(2027, 0, 9, 23, 59))).toBe("sealed");
    expect(capsuleState(capsule, revealAt as number)).toBe("ready");
  });

  it("prefers extra.revealAt over the plain date", () => {
    const capsule = makeItem({
      kind: "capsule",
      date: "2020-01-01",
      extra: { revealAt: "2028-06-15" },
    });
    expect(capsuleRevealAt(capsule)).toBe(Date.UTC(2028, 5, 15));
    expect(capsuleState(capsule, Date.UTC(2027, 0, 1))).toBe("sealed");
  });

  it("returns undated for unusable dates", () => {
    const capsule = makeItem({ kind: "capsule", date: "algum dia" });
    expect(capsuleRevealAt(capsule)).toBeNull();
    expect(capsuleState(capsule, Date.now())).toBe("undated");
  });
});

describe("constellation", () => {
  const members = [
    { id: "a", name: "Aurora", color: "#ff0000" },
    { id: "b", name: "Bia", color: "not-a-color" },
    { id: "c", name: "Céu" },
  ];

  it("places every member inside the viewbox deterministically", () => {
    const first = buildConstellation(members, [], ["b"], 320, 250);
    const second = buildConstellation(members, [], ["b"], 320, 250);
    expect(first).toEqual(second);
    expect(first.nodes).toHaveLength(3);
    for (const node of first.nodes) {
      expect(node.x).toBeGreaterThanOrEqual(0);
      expect(node.x).toBeLessThanOrEqual(320);
      expect(node.y).toBeGreaterThanOrEqual(0);
      expect(node.y).toBeLessThanOrEqual(250);
      expect(node.color).toMatch(/^#[0-9a-f]{6}$/);
    }
    expect(first.nodes.find((node) => node.id === "b")?.fronting).toBe(true);
    expect(first.nodes.find((node) => node.id === "a")?.fronting).toBe(false);
  });

  it("builds edges only for known, distinct members", () => {
    const relationships = [
      makeItem({
        id: "r1",
        kind: "relationship",
        title: "Laço AB",
        extra: { members: ["a", "b"] },
      }),
      makeItem({
        id: "r2",
        kind: "relationship",
        title: "Laço inválido",
        extra: { members: ["a", "x"] },
      }),
      makeItem({
        id: "r3",
        kind: "relationship",
        title: "Laço triplo",
        extra: { members: ["a", "b", "c", "a"] },
      }),
    ];
    const map = buildConstellation(members, relationships, [], 320, 250);
    expect(map.edges.map((edge) => edge.id)).toEqual(["r1", "r3"]);
    expect(map.edges[0].points).toHaveLength(2);
    expect(map.edges[1].points).toHaveLength(3);
    const byId = new Map(map.nodes.map((node) => [node.id, node]));
    expect(map.edges[1].points[0]).toEqual({
      x: byId.get("a")?.x,
      y: byId.get("a")?.y,
    });
  });
});

describe("garden", () => {
  it("lays out plants inside the stage and keeps ids stable", () => {
    const items = ["g1", "g2", "g3", "g4", "g5"].map((id, index) =>
      makeItem({
        id,
        kind: "garden",
        createdAt: `2026-01-0${index + 1}T00:00:00.000Z`,
      }),
    );
    const spots = plantLayout(items);
    expect(spots.map((spot) => spot.id)).toEqual([
      "g1",
      "g2",
      "g3",
      "g4",
      "g5",
    ]);
    for (const [index, spot] of Array.from(spots.entries())) {
      expect(spot.x).toBeGreaterThanOrEqual(0);
      expect(spot.x).toBeLessThanOrEqual(100);
      expect(spot.y).toBeGreaterThanOrEqual(0);
      expect(spot.y).toBeLessThanOrEqual(100);
      expect(spot.scale).toBeGreaterThanOrEqual(0.8);
      expect(spot.scale).toBeLessThanOrEqual(1.2);
      expect(spot.tilt).toBeGreaterThanOrEqual(-10);
      expect(spot.tilt).toBeLessThanOrEqual(10);
      expect(spot.z).toBe(index);
    }
    expect(plantLayout(items)).toEqual(spots);
    const bed = plantLayout(
      Array.from({ length: 80 }, (_, i) =>
        makeItem({ id: "garden-" + i, kind: "garden" }),
      ),
    );
    expect(
      bed.every(
        ({ scale, tilt }) =>
          scale >= 0.8 && scale <= 1.2 && Math.abs(tilt) <= 10,
      ),
    ).toBe(true);
  });

  it("normalizes flower colors and kinds safely", () => {
    expect(flowerColor("rose")).toBe("#e8759b");
    expect(flowerColor("#ABC123")).toBe("#abc123");
    expect(flowerColor("red; background:url(x)")).toBe("#e8759b");
    expect(flowerColor(undefined)).toBe("#e8759b");
    expect(flowerKind("tulip")).toBe("tulip");
    expect(flowerKind("sunflower")).toBe("sunflower");
    expect(flowerKind("bogus")).toBe("daisy");
  });
});

describe("themes", () => {
  it("resolves known themes and falls back safely", () => {
    expect(themeById("ocean").id).toBe("ocean");
    expect(themeById("nope").id).toBe("lavender");
    expect(themeForItem(makeItem({ extra: { theme: "forest" } })).id).toBe(
      "forest",
    );
    expect(themeForItem(makeItem({ extra: { theme: 42 } })).id).toBe(
      "lavender",
    );
  });
});

describe("fronters and members", () => {
  const members = [
    { id: "a", name: "Aurora" },
    { id: "b", name: "Bia" },
    { id: "c", name: "Céu" },
  ];

  it("orders fronters first without duplicates", () => {
    expect(
      orderMembersByFront(members, ["c", "x", "c"]).map((member) => member.id),
    ).toEqual(["c", "a", "b"]);
  });

  it("resolves member names with a gentle fallback", () => {
    expect(memberName(members, "b")).toBe("Bia");
    expect(memberName(members, "missing")).toBe("Alguém do sistema");
    expect(memberName(members, null)).toBe("Alguém do sistema");
  });
});

describe("list parsing", () => {
  it("parses stored arrays and typed lists", () => {
    expect(
      extraStringArray({ interests: ["a", " b ", 3, "a", ""] }, "interests"),
    ).toEqual(["a", "b"]);
    expect(extraStringArray({ interests: "a, b; c\nd" }, "interests")).toEqual([
      "a",
      "b",
      "c",
      "d",
    ]);
    expect(extraStringArray({}, "interests")).toEqual([]);
  });
});

describe("year retrospective", () => {
  const items = [
    makeItem({ id: "m1", kind: "memory", title: "Praia", date: "2026-02-01" }),
    makeItem({
      id: "p1",
      kind: "profile",
      title: "Página da Aurora",
      createdAt: "2026-05-04T00:00:00.000Z",
    }),
    makeItem({
      id: "r1",
      kind: "relationship",
      title: "Laço",
      date: "2025-08-10",
    }),
    makeItem({
      id: "y1",
      kind: "year",
      title: "Nosso 2026",
      extra: {
        year: 2026,
        highlights: ["Mudamos de casa", "Primeiro encontro"],
      },
    }),
    makeItem({
      id: "y2",
      kind: "year",
      title: "Ano inválido",
      extra: { year: "abc" },
    }),
  ];

  it("reads item years from date, createdAt or the year field", () => {
    expect(getItemYear(items[0])).toBe(2026);
    expect(getItemYear(items[1])).toBe(2026);
    expect(getItemYear(items[3])).toBe(2026);
    expect(getItemYear(items[4])).toBeNull();
  });

  it("summarizes a year with counts, highlights and moments", () => {
    const summary = buildYearSummary(items, 2026);
    expect(summary.total).toBe(3);
    expect(summary.counts.memory).toBe(1);
    expect(summary.counts.profile).toBe(1);
    expect(summary.counts.year).toBe(1);
    expect(summary.counts.relationship).toBe(0);
    expect(summary.highlights).toEqual([
      "Mudamos de casa",
      "Primeiro encontro",
    ]);
    expect(summary.moments.map((moment) => moment.id).sort()).toEqual([
      "m1",
      "p1",
      "y1",
    ]);
  });

  it("lists available years descending, including the current one", () => {
    expect(availableYears(items, 2030)).toEqual([2030, 2026, 2025]);
  });
});
