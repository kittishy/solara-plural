import { afterEach, describe, expect, it, vi } from "vitest";
import {
  commitLegacyPush, legacyListEntryKey, previousAppPath, rememberLegacyPush, watchLegacyTraversal,
} from "../browser-history";
import { BACK_GUARD_KEY, pushBackHandler, resetBackStackForTests, skipBackCleanupForNavigation } from "../back-stack";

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

afterEach(() => {
  resetBackStackForTests();
  vi.unstubAllGlobals();
});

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

  it("skips synthetic back-guard entries when computing previousAppPath", () => {
    vi.stubGlobal("window", {
      location: { origin },
      navigation: {
        currentEntry: { index: 2 },
        entries: () => [
          { url: `${origin}/pt-BR/members`, getState: () => ({}) },
          { url: `${origin}/pt-BR/members/item`, getState: () => ({ [BACK_GUARD_KEY]: "solara-back-1" }) },
          { url: `${origin}/pt-BR/members/item`, getState: () => ({}) },
        ],
      },
    });
    expect(previousAppPath()).toBe("/members");
  });
});

describe("mobile back stack", () => {
  it("closes nested overlays in LIFO order on popstate and cleans up on manual close", () => {
    const events = new EventTarget();
    const states: Record<string, unknown>[] = [{ existing: true }];
    const back = vi.fn(() => {
      states.pop();
      events.dispatchEvent(new Event("popstate"));
    });

    vi.stubGlobal("window", {
      location: { origin },
      addEventListener: events.addEventListener.bind(events),
      removeEventListener: events.removeEventListener.bind(events),
      history: {
        get state() {
          return states[states.length - 1];
        },
        pushState(next: Record<string, unknown>) {
          states.push(next);
        },
        back,
      },
    });

    const onCloseSelection = vi.fn();
    const onCloseSheet = vi.fn();
    const cleanupSelection = pushBackHandler(onCloseSelection);
    const cleanupSheet = pushBackHandler(onCloseSheet);
    expect(states.length).toBe(3);

    // Device Back closes top-most sheet first without calling history.back() again.
    states.pop();
    events.dispatchEvent(new Event("popstate"));
    expect(onCloseSheet).toHaveBeenCalledTimes(1);
    expect(onCloseSelection).not.toHaveBeenCalled();
    expect(back).not.toHaveBeenCalled();

    // Cleanup of already-popped sheet is a no-op on history.
    cleanupSheet();
    expect(back).not.toHaveBeenCalled();

    // Manual Cancel of selection pops its synthetic guard cleanly without triggering onCloseSelection.
    cleanupSelection();
    expect(back).toHaveBeenCalledTimes(1);
    expect(onCloseSelection).not.toHaveBeenCalled();
    expect(states).toEqual([{ existing: true }]);
  });

  it("skips history.back() cleanup when closing an overlay due to in-app navigation", () => {
    const events = new EventTarget();
    const states: Record<string, unknown>[] = [{ existing: true }];
    const back = vi.fn();

    vi.stubGlobal("window", {
      location: { origin },
      addEventListener: events.addEventListener.bind(events),
      removeEventListener: events.removeEventListener.bind(events),
      history: {
        get state() {
          return states[states.length - 1];
        },
        pushState(next: Record<string, unknown>) {
          states.push(next);
        },
        back,
      },
    });

    const cleanupMore = pushBackHandler(vi.fn());
    skipBackCleanupForNavigation();
    cleanupMore();

    expect(back).not.toHaveBeenCalled();
  });
});
