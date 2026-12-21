import { createElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { AccountTypeProvider } from "@/components/providers/AccountTypeProvider";
import { LanguageProvider } from "@/components/providers/LanguageProvider";
import { SUPPORTED_LANGUAGES } from "@/lib/i18n";
import { TabBar } from "../TabBar";

type Navigate = (event: { preventDefault: () => void }) => void;
const navigation = vi.hoisted(() => ({
  path: "/",
  actions: new Map<string, Navigate>(),
  push: vi.fn(),
  replace: vi.fn(),
  back: vi.fn(),
  previousAppPath: vi.fn(),
}));
vi.mock("next/navigation", () => ({ useRouter: () => navigation, usePathname: () => navigation.path }));
vi.mock("@/components/navigation/browser-history", () => ({
  previousAppPath: navigation.previousAppPath,
  rememberLegacyPush: vi.fn(),
}));
vi.mock("@/lib/haptics", () => ({ useHaptics: () => ({}) }));
vi.mock("swr", () => ({ default: () => ({}) }));
vi.mock("@/components/glass/BottomSheet", () => ({
  BottomSheet: ({ children }: { children: ReactNode }) => children,
}));
vi.mock("next/link", () => ({
  default: ({ href, onNavigate, ...props }: { href: string; onNavigate: Navigate; "aria-current"?: string }) => {
    navigation.actions.set(href, onNavigate);
    return createElement("a", { href, "aria-current": props["aria-current"] });
  },
}));

describe.each(SUPPORTED_LANGUAGES)("friend profile navigation in %s", (language) => {
  function dock(accountType: "system" | "singlet", route = "/systems/lua") {
    navigation.path = "/" + language + route;
    navigation.actions.clear();
    vi.clearAllMocks();
    const account = { accountType, systemId: "viewer", children: createElement(TabBar) };
    const props = { initialLanguage: language, children: createElement(AccountTypeProvider, account) };
    return renderToStaticMarkup(createElement(LanguageProvider, props));
  }

  it.each(["system", "singlet"] as const)("identifies the friends entry from a profile in %s mode", (mode) => {
    const profile = dock(mode);
    expect(profile).toContain('href="/' + language + '/friends" aria-current="location"');
    expect(profile).toContain(mode === "singlet" ? "translateX(100%)" : "translateX(300%)");
    expect(dock(mode, "/friends")).toContain('href="/' + language + '/friends" aria-current="page"');
  });

  it("reuses the existing friends entry when leaving a profile via the singlet tab", () => {
    dock("singlet");
    navigation.previousAppPath.mockReturnValueOnce("/friends");
    navigation.actions.get("/" + language + "/friends")!({ preventDefault: vi.fn() });
    expect(navigation.back).toHaveBeenCalledOnce();
    expect(navigation.replace).not.toHaveBeenCalled();
    expect(navigation.push).not.toHaveBeenCalled();
  });

  it("opens the localized list from a profile reached through the singlet home", () => {
    dock("singlet");
    navigation.previousAppPath.mockReturnValueOnce("/");
    navigation.actions.get("/" + language + "/friends")!({ preventDefault: vi.fn() });
    expect(navigation.replace).toHaveBeenCalledWith("/" + language + "/friends", undefined);
    expect(navigation.back).not.toHaveBeenCalled();
    expect(navigation.push).not.toHaveBeenCalled();
  });
});
