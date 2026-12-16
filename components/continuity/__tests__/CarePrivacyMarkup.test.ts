import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import Care from "../Care";
import Privacy from "../Privacy";
import type { PanelProps } from "../types";

const current = vi.hoisted(() => ({ language: "en" }));
vi.mock("@/components/providers/LanguageProvider", () => ({ useLanguage: () => current }));

const props: PanelProps = {
  members: [], frontIds: [], create: vi.fn(), update: vi.fn(), remove: vi.fn(),
  items: [{
    id: "1", kind: "comfort", title: "Sem pressa · $&", body: "https://example.org/",
    memberId: null, date: null, extra: {}, createdAt: "", updatedAt: "",
  }],
};

describe("translated care and privacy markup", () => {
  it.each([
    ["en", "Care categories", "Remove", "Move", "Encrypted backup"],
    ["es", "Categorías de cuidado", "Quitar", "Mover", "Copia de seguridad cifrada"],
    ["pt-BR", "Categorias de cuidado", "Remover", "Mover", "Backup criptografado"],
  ])("renders %s controls and keeps the original record title", (language, categories, remove, move, backup) => {
    current.language = language;
    const care = renderToStaticMarkup(createElement(Care, props));
    const privacy = renderToStaticMarkup(createElement(Privacy, props));
    expect(care).toContain('aria-label="' + categories + '"');
    expect(care).toContain('aria-label="' + remove + ' Sem pressa · $&amp;"');
    expect(privacy).toContain('aria-label="' + move + ' Sem pressa · $&amp;');
    expect(privacy).toContain(backup);
  });
});
