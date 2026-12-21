import { createElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { LanguageProvider } from "@/components/providers/LanguageProvider";
import { AccountTypeProvider } from "@/components/providers/AccountTypeProvider";
import { SUPPORTED_LANGUAGES, translations } from "@/lib/i18n";
import { swrKeys } from "@/lib/swr";
import { TabBar } from "../TabBar";
import SettingsPage from "@/app/(dashboard)/settings/page";
import { SingletHome } from "@/app/(dashboard)/SingletHome";

const state = vi.hoisted(() => ({ id: "me", calls: new Set<string>() }));
vi.mock("next/navigation", () => ({ useRouter: () => ({}), usePathname: () => "/notifications" }));
vi.mock("next-auth/react", () => ({
  useSession: () => ({ data: { user: { id: "me", name: "Sol", accountType: "system" } } }),
}));
vi.mock("@/components/navigation/useListPosition", () => ({ useListPosition: () => ({}) }));
vi.mock("@/lib/haptics", () => ({ useHaptics: () => ({}) }));
vi.mock("swr", () => ({
  default: (key: string) => {
    state.calls.add(key);
    return { data: key === swrKeys.notifications ? { unreadCount: 2 } : {
      account: { id: state.id, accountType: "singlet" },
      incomingRequests: [{ requestId: "req" }],
      friends: [
        { id: "friend", name: "Lua", accountType: "system", currentFront: { members: [
          { name: "Lia" },
          { name: "Expired", expiresAt: "2000-01-01T00:00:00Z" },
          { name: "Malformed", expiresAt: "invalid" },
        ] } },
        { id: "friend-2", name: "Ana", accountType: "singlet", currentFront: { members: [{ name: "Private" }] } },
      ],
    } };
  },
}));

describe.each(SUPPORTED_LANGUAGES)("singlet in %s", (language) => {
  const copy = translations[language];
  function view(children: ReactNode) {
    const account = { accountType: "singlet" as const, systemId: "me", children };
    const props = { initialLanguage: language, children: createElement(AccountTypeProvider, account) };
    return renderToStaticMarkup(createElement(LanguageProvider, props));
  }

  it("replaces system tabs with friends, notifications and settings", () => {
    const html = view(createElement(TabBar));
    for (const page of ["friends", "notifications", "settings"]) expect(html).toContain("/" + language + "/" + page);
    expect(html).not.toMatch(/\/(front|members|notes)|aria-haspopup="dialog"/);
    expect(html).toContain("translateX(200%)");
    expect(html).toContain(copy.nav.unreadNotifications.replace("{n}", "2"));
  });

  it("trusts the validated type over the JWT and keeps account controls", () => {
    const html = view(createElement(SettingsPage));
    expect(html).not.toMatch(/\/settings\/(import|custom-fields|integrations)/);
    for (const text of [copy.settings.accountType, copy.settings.singlet, copy.settings.exportData, copy.settings.signOut]) {
      expect(html).toContain(text);
    }
  });

  it("only shows active grants for system friends on the correct account", () => {
    state.id = "me";
    state.calls.clear();
    const home = view(createElement(SingletHome, { name: "Sol" }));
    expect(Array.from(state.calls)).toEqual([swrKeys.friends]);
    expect(home).toContain("/systems/friend");
    expect(home).toContain("/friends?tab=received");
    expect(home).toContain("/friends?invite=1");
    expect(home).toContain('href="/' + language + '/friends"');
    expect(home).toContain(copy.common.seeAll + " · " + copy.nav.friends);
    expect(home).toContain("Lua");
    expect(home).toContain("Lia");
    expect(home).toContain(copy.home.nowFronting);
    expect(home).not.toMatch(/Expired|Malformed|Private/);
    state.id = "other";
    expect(view(createElement(SingletHome, { name: "Sol" }))).not.toContain("Lua");
  });
});
