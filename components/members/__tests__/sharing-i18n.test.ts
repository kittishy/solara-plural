import { createElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { LanguageProvider } from "@/components/providers/LanguageProvider";
import { AccountTypeProvider } from "@/components/providers/AccountTypeProvider";
import PrivacySettingsPage from "@/app/(dashboard)/settings/privacy/page";
import { SUPPORTED_LANGUAGES, translations } from "@/lib/i18n";
import { AvatarUpload } from "../AvatarUpload";
import { CustomFieldInputs } from "../CustomFieldInputs";

vi.mock("next/navigation", () => ({ useRouter: () => ({}), usePathname: () => "/settings/privacy" }));

describe.each(SUPPORTED_LANGUAGES)("sharing information in %s", language => {
  const text = translations[language];
  function view(children: ReactNode, accountType: "system" | "singlet" = "system") {
    const account = { accountType, systemId: "test", children };
    const props = { initialLanguage: language, children: createElement(AccountTypeProvider, account) };
    return renderToStaticMarkup(createElement(LanguageProvider, props));
  }
  it("explains the default for existing and new friendships and links to the controls", () => {
    const html = view(createElement(PrivacySettingsPage));
    expect(html).toContain(`href="/${language}/friends"`);
    expect(html).toContain(text.privacy.dataPrivateDesc);
    const phrases = {
      en: ["existing", "new friendships", "new members", "notes", "custom fields", "older versions"],
      es: ["anteriores", "nuevas amistades", "nuevos miembros", "notas", "campos personalizados", "versiones anteriores"],
      "pt-BR": ["amizades antigas", "novas amizades", "novos membros", "notas", "campos personalizados", "versões antigas"],
    };
    for (const phrase of phrases[language]) expect(html.toLowerCase()).toContain(phrase);
    expect(html).toContain('role="switch"');
  });
  it("keeps singlet privacy focused on friends without system controls", () => {
    const html = view(createElement(PrivacySettingsPage), "singlet");
    expect(html).toContain(text.privacy.singletDesc);
    expect(html).toContain(`href="/${language}/friends"`);
    expect(html).not.toContain(text.privacy.dataPrivateDesc);
    expect(html).not.toContain('role="switch"');
  });
  it("localizes member form controls without translating user labels", () => {
    const fields = view(createElement(CustomFieldInputs, {
      fields: [
        { id: "yes", name: "Lua", type: "checkbox", options: [] },
        { id: "no", name: "Sol", type: "checkbox", options: [] },
        { id: "choice", name: "Vento", type: "select", options: [] },
      ],
      values: { yes: "true" }, onChange: vi.fn(),
    }));
    expect(fields).toContain(text.members.checkboxYes);
    expect(fields).toContain(text.members.checkboxNo);
    expect(fields).toContain("Vento");
    const avatar = view(createElement(AvatarUpload, { memberColor: "#777777", memberName: "Lia", onUpload: vi.fn() }));
    expect(avatar).toContain(text.avatar.upload);
    expect(avatar).toContain(text.avatar.uploadPhoto);
  });
});
