import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import MembersPage from "@/app/(dashboard)/members/page";
import { AccountTypeProvider } from "@/components/providers/AccountTypeProvider";
import { LanguageProvider } from "@/components/providers/LanguageProvider";
import { SUPPORTED_LANGUAGES, translations } from "@/lib/i18n";
import { swrKeys } from "@/lib/swr";

vi.mock("next/navigation", () => ({ useRouter: () => ({}), usePathname: () => "/members" }));
vi.mock("@/components/navigation/useListPosition", () => ({
  useListPosition: () => ({ filters: { search: "aria" } }),
}));
vi.mock("@/components/providers/ToastProvider", () => ({ useToast: () => ({}) }));
vi.mock("@/lib/haptics", () => ({ useHaptics: () => ({}) }));
vi.mock("swr", () => ({
  default: (key: string) => ({
    data: key === swrKeys.members ? {
      data: [{ id: "a", name: "Ária", tags: [] }, { id: "b", name: "Luna", tags: [] }], total: 2,
    } : null,
  }),
}));

describe.each(SUPPORTED_LANGUAGES)("member selection in %s", (language) => {
  const label = { "pt-BR": "Selecionar", en: "Select", es: "Seleccionar" }[language];
  function page(accountType: "singlet" | "system") {
    const props = { accountType, systemId: "sys", children: createElement(MembersPage) };
    const languageProps = { initialLanguage: language, children: createElement(AccountTypeProvider, props) };
    return renderToStaticMarkup(createElement(LanguageProvider, languageProps));
  }
  it("offers selection while preserving the search result, profile and front action", () => {
    const html = page("system");
    expect(html).toContain(label);
    expect(html).toContain("/members/a");
    expect(html).not.toContain("/members/b");
    expect(html).toContain(translations[language].front.addNamedMember.replace("{name}", "Ária"));
  });
  it("does not offer bulk actions to a singlet", () => {
    expect(page("singlet")).not.toContain(label);
  });
});
