import { readFileSync } from "node:fs";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { HomeContent } from "@/app/(dashboard)/HomeContent";
import FrontPage from "@/app/(dashboard)/front/page";
import MembersPage from "@/app/(dashboard)/members/page";
import NotesPage from "@/app/(dashboard)/notes/page";
import { swrKeys } from "@/lib/swr";
import { LanguageProvider } from "@/components/providers/LanguageProvider";
import { SUPPORTED_LANGUAGES, translations } from "@/lib/i18n";
import { NavBar } from "../NavBar";
import { TabBar } from "../TabBar";

const location = vi.hoisted(() => ({ path: "/" }));
vi.mock("next/navigation", () => ({ useRouter: () => ({}), usePathname: () => location.path }));
vi.mock("@/components/navigation/useListPosition", () => ({ useListPosition: () => ({ filters: { search: "", category: null } }) }));
vi.mock("@/components/providers/ToastProvider", () => ({ useToast: () => ({}) }));
vi.mock("@/lib/haptics", () => ({ useHaptics: () => ({}) }));
vi.mock("swr", () => ({
  default: (key: string) => {
    const date = "2026-12-16T12:00:00Z";
    const data: Record<string, unknown> = {
      [swrKeys.notifications]: { unreadCount: 2 },
      [swrKeys.members]: { data: [{ id: "1", name: "Lua", color: "#FFC700" }] },
      [swrKeys.front]: { id: "active", memberIds: ["1"], startedAt: date },
      [swrKeys.notes]: [{ id: "2", category: "Hoje", title: "Sol", content: "", updatedAt: date }],
    };
    return { data: data[key] };
  },
}));

describe.each(SUPPORTED_LANGUAGES)("dashboard in %s", (language) => {
  const copy = translations[language];
  function view(children: React.ReactNode, path = "") {
    location.path = "/" + language + path;
    const props = { initialLanguage: language, children };
    return renderToStaticMarkup(createElement(LanguageProvider, props));
  }

  it("opens with the system greeting and keeps quick actions and front controls accessible", () => {
    const home = view(createElement(HomeContent, {
      systemName: "Sol", renderedAt: "2026-12-16T12:00:00Z",
      memberCount: 1, noteCount: 0, friendCount: 0, hasFrontHistory: false,
      frontingMembers: [{ id: "1", name: "Lua", avatarUrl: null, color: null, pronouns: null }],
      currentFrontSnapshot: null, recentMembers: [],
    }));
    expect(home.match(/<h1[^>]*>(.*?)<\/h1>/)?.[1]).toBe(copy.home.greeting.replace("{name}", "Sol"));
    expect(home).toContain('href="/' + language + '/continuity"');
    expect(home).toContain(copy.front.removeNamedMember.replace("{name}", "Lua"));
    expect(home).toContain(copy.dashboard.quickActions);
    for (const route of ["/friends", "/front", "/notes", "/members/new"]) {
      expect(home).toContain('href="/' + language + route + '"');
    }
  });

  it("names the member on removal and retains list navigation without low-contrast controls", () => {
    const remove = copy.front.removeNamedMember.replace("{name}", "Lua");
    const front = view(createElement(FrontPage), "/front");
    expect(front).toContain('aria-label="' + remove + '"');
    expect(front).toContain(copy.front.setRole);
    expect(front).toContain("<h2");
    const members = view(createElement(MembersPage), "/members");
    expect(members).toContain('aria-label="' + remove + '"');
    expect(members).not.toContain("text-ios-green");
    const notes = view(createElement(NotesPage), "/notes");
    expect(notes).toContain('href="/' + language + '/notes/2"');
    expect(notes).toContain('aria-pressed="true"');
    expect(notes).not.toContain("solara-surface");
  });

  it("keeps the current tab marker, back link and unread announcement", () => {
    const dock = view(createElement(TabBar), "/members/1");
    expect(dock).toContain('aria-current="location"');
    expect(dock).toContain("translateX(100%)");
    expect(dock).toContain(copy.nav.unreadNotifications.replace("{n}", "2"));
    expect(dock).toContain("bottom-0");
    expect(view(createElement(TabBar), "/members/new")).toBe("");
    const bar = view(createElement(NavBar, { backHref: "/members" }));
    expect(bar).toContain('href="/' + language + '/members"');
    expect(bar).not.toContain("glass-bar");
  });
});

it("keeps the four tab targets aligned and clear of system insets", () => {
  const css = readFileSync("app/globals.css", "utf8");
  const dock = css.match(/\.solara-tab-dock\s*\{([^}]+)\}/)?.[1];
  for (const edge of ["left", "right", "bottom"]) expect(dock).toContain("var(--safe-" + edge + ")");
  expect(css.match(/\.solara-tab-marker\s*\{([^}]+)\}/)?.[1]).toContain("width: 25%");
  expect(css).toContain("var(--solara-wallpaper-image, none)");
  expect(css).not.toContain("radial-gradient(");
});
