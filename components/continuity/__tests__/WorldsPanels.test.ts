import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { it, expect, vi } from "vitest";
import Messages from "../Messages";
import Organize from "../Organize";
import { Garden } from "../WorldsArt";
import Worlds from "../Worlds";
import Care from "../Care";
import Privacy from "../Privacy";
import type { PanelProps } from "../types";

const current = vi.hoisted(() => ({ language: "en" }));
vi.mock("@/components/providers/LanguageProvider", () => ({
  useLanguage: () => current,
}));
const props: PanelProps = {
  members: [
    { id: "m", name: "Alma" },
    { id: "b", name: "Clarice" },
  ],
  items: [],
  frontIds: [],
  create: vi.fn(),
  update: vi.fn(),
  remove: vi.fn(),
};
it.each([
  ["pt-BR", "Cartas", "Agenda", "Constelação"],
  ["en", "Letters", "Schedule", "Constellation"],
  ["es", "Cartas", "Agenda", "Constelación"],
])(
  "labels each active subsection without adding another page title (%s)",
  (language, mail, agenda, stars) => {
    current.language = language;
    [Messages, Organize, Worlds].forEach((Component, i) => {
      const html = renderToStaticMarkup(createElement(Component, props));
      expect(html).toMatch(
        new RegExp("<h2[^>]*>" + [mail, agenda, stars][i] + "</h2>"),
      );
      expect(html).toContain("<select");
      expect(html).not.toContain("<h1");
    });
  },
);
it("keeps only the selected care tab in the keyboard sequence", () => {
  current.language = "en";
  const html = renderToStaticMarkup(createElement(Care, props));
  expect(html).not.toContain("<h1");
  expect(html.match(/tabindex="-1"/gi)).toHaveLength(3);
  expect(html).toContain('aria-selected="true"');
});
it("keeps active record names folded without hiding the trash or backup", () => {
  current.language = "en";
  const item = {
    id: "1",
    kind: "event",
    title: "My appointment",
    body: "",
    date: null,
    memberId: null,
    extra: {},
    createdAt: "",
    updatedAt: "",
  };
  const html = renderToStaticMarkup(
    createElement(Privacy, {
      ...props,
      items: [
        item,
        {
          ...item,
          id: "2",
          title: "Deleted entry",
          extra: { trashedAt: "2026-03-10T12:00:00Z" },
        },
      ],
    }),
  );
  expect(html).toMatch(
    /<details[^>]*><summary[^>]*>.*My appointment.*<\/details>/,
  );
  expect(html.replace(/<details.*?<\/details>/g, "")).toContain(
    "Deleted entry",
  );
  expect(html).toContain("Encrypted backup");
  expect(html).not.toContain("<h1");
});

it("keeps each plant reachable even when the same spot would be chosen twice", () => {
  const items = Array.from({ length: 30 }, (_, i) => ({
    id: String(i),
    kind: "garden",
    title: "Flower " + i,
    body: "",
    date: null,
    memberId: null,
    extra: {},
    createdAt: "",
    updatedAt: "",
  }));
  const html = renderToStaticMarkup(createElement(Garden, { items }));
  expect(html.match(/href="#registro-/g)).toHaveLength(30);
  expect(html).toContain("grid-template-columns:repeat(5");
});
