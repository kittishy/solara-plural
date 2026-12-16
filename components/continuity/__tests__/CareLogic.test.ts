import { describe, expect, it } from "vitest";
import {
  CARE_KINDS,
  CARE_KIND_LABELS,
  SENSORY_TAGS,
  groupByCareKind,
  isCareKind,
  normalizeComfortUrl,
  phraseItems,
  sensoryTagsFromExtra,
  settingValue,
  toggleTag,
  upsertSettingInput,
  type CareItem,
} from "../CareLogic";

function item(partial: Partial<CareItem> & Pick<CareItem, "id" | "kind" | "title">): CareItem {
  return {
    body: "",
    extra: {},
    ...partial,
  };
}

describe("care kinds", () => {
  it("keeps the four supported kinds in a stable order", () => {
    expect(CARE_KINDS).toEqual(["comfort", "phrase", "orientation", "sensory"]);
  });

  it("labels kinds in warm PT-BR with accents", () => {
    expect(CARE_KIND_LABELS.comfort).toBe("Conforto");
    expect(CARE_KIND_LABELS.phrase).toBe("Frases");
    expect(CARE_KIND_LABELS.orientation).toBe("Orientação");
    expect(CARE_KIND_LABELS.sensory).toBe("Sensorial");
  });

  it("narrows unknown kinds safely", () => {
    expect(isCareKind("comfort")).toBe(true);
    expect(isCareKind("note")).toBe(false);
  });
});

describe("groupByCareKind", () => {
  it("groups items and drops kinds this section does not own", () => {
    const grouped = groupByCareKind([
      item({ id: "1", kind: "phrase", title: "Estou aqui" }),
      item({ id: "2", kind: "comfort", title: "Playlist calma" }),
      item({ id: "3", kind: "note", title: "Fora do escopo" }),
      item({ id: "4", kind: "phrase", title: "Respira" }),
    ]);

    expect(grouped.phrase.map((entry) => entry.id)).toEqual(["1", "4"]);
    expect(grouped.comfort.map((entry) => entry.id)).toEqual(["2"]);
    expect(grouped.orientation).toEqual([]);
    expect(grouped.sensory).toEqual([]);
  });
});

describe("normalizeComfortUrl", () => {
  it("accepts http and https links", () => {
    expect(normalizeComfortUrl("https://exemplo.com/pausa")).toEqual({
      ok: true,
      url: "https://exemplo.com/pausa",
    });
    expect(normalizeComfortUrl("http://exemplo.com")).toEqual({
      ok: true,
      url: "http://exemplo.com/",
    });
  });

  it("adds https when the scheme is missing", () => {
    expect(normalizeComfortUrl("exemplo.com/musica")).toEqual({
      ok: true,
      url: "https://exemplo.com/musica",
    });
  });

  it("refuses empty, non-web and scriptable links", () => {
    expect(normalizeComfortUrl("   ").ok).toBe(false);
    expect(normalizeComfortUrl("javascript:alert(1)").ok).toBe(false);
    expect(normalizeComfortUrl("ftp://exemplo.com").ok).toBe(false);
    expect(normalizeComfortUrl("data:text/html,oi").ok).toBe(false);
  });
});

describe("settings helpers", () => {
  it("reads the current value of a setting kind", () => {
    const items = [
      item({ id: "o1", kind: "orientation", title: "Orientação", body: "  Frente: Ana  " }),
    ];
    expect(settingValue(items, "orientation")).toBe("Frente: Ana");
    expect(settingValue(items, "sensory")).toBe("");
  });

  it("builds an upsert payload that keeps the canonical title", () => {
    expect(upsertSettingInput("sensory", "  Luz baixa, som baixo  ")).toEqual({
      kind: "sensory",
      title: "Sensorial",
      body: "Luz baixa, som baixo",
    });
  });

  it("toggles sensory tags without mutating the input", () => {
    const original = ["Luz baixa"];
    const added = toggleTag(original, "Som baixo");
    expect(added).toEqual(["Luz baixa", "Som baixo"]);
    expect(original).toEqual(["Luz baixa"]);
    expect(toggleTag(added, "Som baixo")).toEqual(["Luz baixa"]);
    expect(toggleTag(added, "   ")).toEqual(added);
    expect(toggleTag(added, "Luz baixa")).toEqual(["Som baixo"]);
    expect(SENSORY_TAGS.length).toBeGreaterThanOrEqual(4);
  });

  it("reads sensory tags defensively from extra", () => {
    expect(sensoryTagsFromExtra({ tags: ["Luz baixa", "", 7, "Som baixo"] })).toEqual([
      "Luz baixa",
      "Som baixo",
    ]);
    expect(sensoryTagsFromExtra({ tags: "Luz baixa" })).toEqual([]);
    expect(sensoryTagsFromExtra({})).toEqual([]);
  });
});

describe("phraseItems", () => {
  it("keeps only usable phrases", () => {
    const items = [
      item({ id: "1", kind: "phrase", title: "  Estou aqui  " }),
      item({ id: "2", kind: "phrase", title: "   " }),
      item({ id: "3", kind: "comfort", title: "Playlist" }),
    ];
    expect(phraseItems(items).map((entry) => entry.id)).toEqual(["1"]);
  });
});
