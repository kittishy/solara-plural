import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { SharedProfiles } from "../SharedProfiles";
import { LanguageProvider } from "@/components/providers/LanguageProvider";
import { SUPPORTED_LANGUAGES, translations } from "@/lib/i18n";
vi.mock("next/navigation", () => ({
  useRouter: () => ({}),
  usePathname: () => "/",
}));
const base = {
  id: "m",
  name: "Maya",
  visibility: "profile" as const,
  description: "Desc",
  role: "roleText",
  tags: ["music"],
  color: "#b8aefa",
  avatarUrl: null,
  pronouns: "she/her",
  notes: "never show me",
  expiresAt: null,
};
describe.each(SUPPORTED_LANGUAGES)("shared member detail in %s", (language) => {
  function view(
    members: Parameters<typeof SharedProfiles>[0]["members"],
    frontIds: string[] = [],
  ) {
    const props = {
      initialLanguage: language,
      children: createElement(SharedProfiles, { members, frontIds }),
    } as const;
    return renderToStaticMarkup(createElement(LanguageProvider, props));
  }
  it("shows approved details once even when the member is fronting", () => {
    const html = view([base], ["m"]);
    expect(html).toContain(translations[language].front.currentlyFronting);
    expect(html.match(/<details/g)).toHaveLength(1);
    expect(html).toContain("she/her");
    expect(html).toContain('id="member-m"');
    expect(html).toContain(language === "en" ? "View profile" : "Ver perfil");
    expect(html).toContain("roleText");
    expect(html).toContain("music");
    expect(html).toContain("Desc");
    expect(html).not.toContain("never show me");
  });
  it("uses the current front sequence without exposing unrelated profiles", () => {
    const html = view(
      [base, { ...base, id: "m2", name: "Zeta" }],
      ["m2", "m", "hidden"],
    );
    expect(html.indexOf("Zeta")).toBeLessThan(html.indexOf("Maya"));
    expect(html).not.toContain("member-hidden");
  });
  it("removes expired profiles and never fills absent fields from front data", () => {
    const html = view(
      [
        { ...base, expiresAt: "2020-01-01T00:00:00.000Z" },
        {
          ...base,
          id: "m2",
          name: "Sun",
          pronouns: null,
          description: null,
          role: null,
          tags: [],
          color: null,
        },
      ],
      ["m"],
    );
    expect(html).toContain("Sun");
    for (const hidden of [
      "Maya",
      "she/her",
      "roleText",
      "music",
      "never show me",
      "#b8aefa",
      translations[language].front.currentlyFronting,
    ])
      expect(html).not.toContain(hidden);
  });
});
