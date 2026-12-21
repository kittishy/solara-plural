import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { it, expect, vi } from "vitest";
import { type Language, translations } from "@/lib/i18n";
import { FriendRow } from "../FriendRow";
import { LanguageProvider } from "@/components/providers/LanguageProvider";
vi.mock("next/navigation", () => ({
  useRouter: () => ({}),
  usePathname: () => "/",
}));
const friend = {
  id: "ally",
  name: "Rose",
  accountType: "system",
  sharedMembers: [
    { id: "s", name: "Leaf" },
    { id: "m", name: "Sunny" },
    { id: "x", name: "Hidden", expiresAt: "2000-01-01T00:00:00Z" },
  ],
  currentFront: {
    members: [
      { id: "s", name: "Leaf" },
      { id: "x", name: "Hidden" },
    ],
  },
};
function render(canShare: boolean, person = friend, language: Language = "en") {
  const props = {
    initialLanguage: language,
    children: createElement(FriendRow, {
      friend: person,
      canShare,
      onRemove: vi.fn(),
      onShare: vi.fn(),
    }),
  } as const;
  return renderToStaticMarkup(createElement(LanguageProvider, props));
}
it("links to approved profiles from the friends list and removes expired names", () => {
  const html = render(true);
  for (const id of ["s", "m"])
    expect(html).toContain("/systems/ally#member-" + id);
  expect(html).not.toContain("Hidden");
});
it("never shows former members for a singlet, or sharing controls for a singlet viewer", () => {
  const html = render(false, { ...friend, accountType: "singlet" });
  expect(html).not.toContain("#member-");
  expect(html).not.toContain("Leaf");
  expect(html).not.toContain("Sunny");
  expect(html).not.toContain("Sharing settings");
});

it.each([
  ["pt-BR", "Compartilhar", "Mais opções", "Ver perfil"],
  ["en", "Share", "More options", "View profile"],
  ["es", "Compartir", "Más opciones", "Ver perfil"],
] as const)(
  "names the main actions and keeps removal out of primary controls in %s",
  (lang, share, more, profile) => {
    const html = render(true, friend, lang);
    expect(html).toContain(profile + " · </span>Rose");
    expect(html).toContain(more + " · Rose");
    expect(html).toContain(">" + share + "<");
    expect(html).toContain(translations[lang].sharing.front);
    expect(html).toContain('aria-expanded="false"');
    expect(html).not.toContain(translations[lang].friends.removeFriend);
    expect(render(false, friend, lang)).not.toContain(">" + share + "<");
  },
);
