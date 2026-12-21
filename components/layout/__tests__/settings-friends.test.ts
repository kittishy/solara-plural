import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import FriendsPage from "@/app/(dashboard)/friends/page";
import SettingsPage from "@/app/(dashboard)/settings/page";
import { LanguageProvider } from "@/components/providers/LanguageProvider";
import { SUPPORTED_LANGUAGES, translations } from "@/lib/i18n";

vi.mock("next/navigation", () => ({ useRouter: () => ({}), usePathname: () => "/" }));
vi.mock("next-auth/react", () => ({
  useSession: () => ({ data: { user: { name: "Lua", isAdmin: true } } }),
}));
vi.mock("@/components/navigation/useListPosition", () => ({ useListPosition: () => ({}) }));
vi.mock("@/components/providers/ToastProvider", () => ({ useToast: () => ({}) }));
vi.mock("@/lib/haptics", () => ({ useHaptics: () => ({}) }));
vi.mock("swr", () => ({
  default: () => ({
    data: {
      friends: [],
      blocks: { blockedByMe: [{}] },
      incomingRequests: Array.from({ length: 125 }, () => ({ from: { name: "Lua" } })),
    },
  }),
}));

describe.each(SUPPORTED_LANGUAGES)("settings and friends in %s", (language) => {
  const { settings, friends } = translations[language];
  function view(children: React.ReactNode) {
    const props = { initialLanguage: language, children };
    return renderToStaticMarkup(createElement(LanguageProvider, props));
  }

  it("keeps account actions keyboard accessible and settings grouped under headings", () => {
    const html = view(createElement(SettingsPage));
    for (const title of [
      settings.adminSection,
      settings.appearance,
      settings.customization,
      settings.account,
      settings.data,
    ]) {
      expect(html.match(/<h2[^>]*>[^<]+<\/h2>/g)?.join(" ")).toContain(title);
    }
    const buttons = html.match(/<button\b[\s\S]*?<\/button>/g)?.join(" ");
    for (const action of [settings.accountType, settings.exportData, settings.signOut]) {
      expect(buttons).toContain(action);
    }
    for (const link of [
      "/admin",
      "/settings/profile",
      "/settings/privacy",
      "/settings/delete-account",
    ]) {
      expect(html).toContain(link);
    }
  });

  it("exposes all four filters, their current selection and the blocked count", () => {
    const html = view(createElement(FriendsPage));
    const filters = html.match(/<button[^>]+aria-pressed="[a-z]+"[\s\S]*?<\/button>/g) ?? [];
    expect(filters).toHaveLength(4);
    [friends.friends, friends.received, friends.sent, friends.blocked].forEach((label, i) => {
      expect(filters[i]).toContain(label);
      expect(filters[i]).toContain(`aria-pressed="${i === 0}"`);
      expect(filters[i]).toContain('aria-controls="friends-list"');
      expect(filters[i]).not.toContain("sr-only");
    });
    expect(filters[1]).toContain(">125<");
    expect(filters[3]).toContain(">1<");
  });

  it("labels the add action before the filters and offers pending requests on an empty list", () => {
    const html = view(createElement(FriendsPage));
    expect(html.split('role="group"')[0]).toContain(friends.addFriend);
    const list = html.split('id="friends-list"')[1];
    expect(list).toContain(friends.noFriends);
    expect(list).toContain({ en: "View requests", es: "Ver solicitudes", "pt-BR": "Ver pedidos" }[language]);
  });
});
