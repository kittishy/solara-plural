import { afterEach, describe, expect, it, vi } from "vitest";
import {
  commitLegacyPush, legacyListEntryKey, previousAppPath, rememberLegacyPush, watchLegacyTraversal,
} from "../browser-history";

const origin = "https://solara.test";

function historyFrom(...entries: (string | null)[]) {
  vi.stubGlobal("window", {
    location: { origin },
    navigation: {
      currentEntry: { index: entries.length - 1 },
      entries: () => entries.map((url) => ({ url })),
    },
  });
}

afterEach(() => vi.unstubAllGlobals());

describe("previous app screen", () => {
  it("finds the immediately preceding internal screen, including localized lists", () => {
    historyFrom(`${origin}/pt-BR`, `${origin}/pt-BR/members?filter=active`, `${origin}/pt-BR/members/item`);
    expect(previousAppPath()).toBe("/members");
  });

  it.each([null, `${origin}/pt-BR/login`, "https://example.test/", `${origin}/api/members`])(
    "chooses the parent fallback when the previous entry is %s",
    (entry) => {
      historyFrom(entry, `${origin}/pt-BR/members/item`);
      expect(previousAppPath()).toBeNull();
    },
  );

  it("chooses the fallback for a direct link and for browsers without the API", () => {
    historyFrom(`${origin}/pt-BR/members/item`);
    expect(previousAppPath()).toBeNull();
    vi.stubGlobal("window", { location: { origin }, history: { state: null } });
    expect(previousAppPath()).toBeNull();
  });

  it("marks an app push in older WebViews without treating a direct entry as a previous visit", () => {
    const location = { origin, pathname: "/pt-BR/notes", href: `${origin}/pt-BR/notes` };
    let state = { existing: true };
    vi.stubGlobal("window", {
      location,
      history: { get state() { return state; }, replaceState: (next: typeof state) => { state = next; } },
    });

    expect(previousAppPath()).toBeNull();
    rememberLegacyPush("/pt-BR/notes/item");
    location.pathname = "/pt-BR/notes/item";
    commitLegacyPush();
    expect(previousAppPath()).toBe("/notes");
    expect(state.existing).toBe(true);
  });

  it("recovers an older WebView's entry after Next replaces the history state", () => {
    const events = new EventTarget();
    const location = { origin, pathname: "/pt-BR/notes" };
    vi.stubGlobal("window", {
      location,
      addEventListener: events.addEventListener.bind(events),
      removeEventListener: events.removeEventListener.bind(events),
      history: { state: {}, replaceState: vi.fn() },
    });
    const stop = watchLegacyTraversal();
    try {
      const state = { solaraPreviousAppPath: "/pt-BR", solaraListEntry: "previous-list-visit" };
      events.dispatchEvent(Object.assign(new Event("popstate"), { state }));
      expect(previousAppPath()).toBe("/");
      expect(legacyListEntryKey()).toBe("previous-list-visit");

      location.pathname = "/pt-BR/members";
      expect(previousAppPath()).toBeNull();
      expect(legacyListEntryKey()).toBeUndefined();
    } finally {
      stop?.();
    }
  });
});
