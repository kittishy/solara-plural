import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { it, expect, vi, describe } from "vitest";
import { SharingEditor, sharingRequest } from "../SharingEditor";
import { friendSharePresets } from "@/lib/friend-visibility";
import { LanguageProvider } from "@/components/providers/LanguageProvider";
import { SUPPORTED_LANGUAGES, translations } from "@/lib/i18n";
vi.mock("next/navigation", () => ({
  useRouter: () => ({}),
  usePathname: () => "/",
}));
const fields = friendSharePresets.essential.fieldVisibility;
it("never sends an expiry, bulk update or member override when setting a default", () => {
  expect(sharingRequest("default", "essential", fields, "24")).toEqual({
    method: "PUT",
    body: { scope: "default", preset: "essential" },
  });
  expect(
    sharingRequest("default", "custom", { ...fields, notes: true }, "24"),
  ).toEqual({
    method: "PUT",
    body: { scope: "default", visibility: "profile", fieldVisibility: fields },
  });
});
it("clears just the selected member override, even if a time limit was set", () => {
  expect(sharingRequest("abc", "inherit", fields, "168")).toEqual({
    method: "PUT",
    body: { memberId: "abc", inherit: true },
  });
  expect(sharingRequest("*", "profile", fields, "24")).toEqual({
    method: "PATCH",
    body: { preset: "profile", durationHours: 24 },
  });
  expect(sharingRequest("abc", "private", fields, "24")).toEqual({
    method: "PUT",
    body: { memberId: "abc", preset: "private", durationHours: null },
  });
});
describe.each(SUPPORTED_LANGUAGES)("sharing controls %s", (language) => {
  const labels = {
    "pt-BR": "Padrão desta amizade",
    en: "Friendship default",
    es: "Por defecto para esta amistad",
  };
  const children = createElement(SharingEditor, {
    defaultShare: friendSharePresets.essential,
    members: [
      {
        ...friendSharePresets.private,
        id: "abc",
        name: "Soleil",
        inherited: false,
        isArchived: false,
        expiresAt: null,
      },
    ],
    saving: false,
    onSave: vi.fn(),
  });
  const props = { initialLanguage: language, children };
  it("starts with the current friendship preset, without a duration or a bulk action", () => {
    const html = renderToStaticMarkup(createElement(LanguageProvider, props));
    expect(html).toContain(labels[language]);
    expect(html).toContain('<option value="default" selected="">');
    const selected = html.match(
      /<input[^>]*type="radio"[^>]*checked=""[^>]*>/g,
    );
    expect(selected).toHaveLength(1);
    expect(selected?.[0]).toContain('value="essential"');
    expect(html).toContain(translations[language].sharing.essential);
    expect(html).toContain("Soleil");
    expect(html).not.toContain(translations[language].sharing.duration);
  });
  it("opens a saved custom default even before any members exist", () => {
    const custom = {
      ...friendSharePresets.profile,
      fieldVisibility: { ...fields, role: true },
    };
    const customProps = {
      initialLanguage: language,
      children: createElement(SharingEditor, {
        defaultShare: custom,
        members: [],
        saving: false,
        onSave: vi.fn(),
      }),
    };
    const html = renderToStaticMarkup(
      createElement(LanguageProvider, customProps),
    );
    const selected = html.match(
      /<input[^>]*type="radio"[^>]*checked=""[^>]*>/g,
    );
    expect(selected?.[0]).toContain('value="custom"');
    expect(html.match(/type="checkbox"/g)).toHaveLength(6);
    expect(html.match(/type="checkbox"[^>]*checked/g)).toHaveLength(4);
  });
  it("explains inherited settings in the member editor and privacy settings", () => {
    const { privacy, members } = translations[language];
    const phrase = {
      "pt-BR": "padrão de cada amizade",
      en: "each friendship’s default",
      es: "configuración de cada amistad",
    }[language];
    expect(members.newMemberSharing.toLowerCase()).toContain(phrase);
    expect(privacy.sharingHint).toContain(labels[language]);
  });
});
