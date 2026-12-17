import { stripLanguageFromPathname } from "@/lib/i18n";
import { BACK_GUARD_KEY } from "./back-stack";

type BrowserNavigationEntry = {
  url: string | null;
  getState?: () => unknown;
};

type BrowserNavigation = {
  currentEntry: { index: number; key: string } | null;
  entries(): BrowserNavigationEntry[];
};

const excludedRoutes = new Set(["api", "login", "register", "forgot-password", "reset-password", "maintenance"]);
const LEGACY_PREVIOUS = "solaraPreviousAppPath";
export const LIST_ENTRY_KEY = "solaraListEntry";
let pendingLegacyPush: { from: string; to: string } | null = null;
let legacyTraversal: { pathname: string; previous?: string; listKey?: string } | null = null;

function browserNavigation() {
  return (window as Window & { navigation?: BrowserNavigation }).navigation;
}

export function currentNavigationKey() {
  return browserNavigation()?.currentEntry?.key;
}

export function legacyListEntryKey() {
  const stored = window.history.state?.[LIST_ENTRY_KEY];
  if (typeof stored === "string") return stored;
  return legacyTraversal?.pathname === window.location.pathname ? legacyTraversal?.listKey : undefined;
}

export function watchLegacyTraversal() {
  if (browserNavigation()) return;
  function onPopState(event: PopStateEvent) {
    pendingLegacyPush = null;
    const previous = event.state?.[LEGACY_PREVIOUS];
    const listKey = event.state?.[LIST_ENTRY_KEY];
    legacyTraversal = {
      pathname: window.location.pathname,
      previous: typeof previous === "string" ? previous : undefined,
      listKey: typeof listKey === "string" ? listKey : undefined,
    };
  }
  window.addEventListener("popstate", onPopState);
  return () => {
    window.removeEventListener("popstate", onPopState);
    legacyTraversal = null;
  };
}

function restoreLegacyPrevious() {
  const stored = window.history.state?.[LEGACY_PREVIOUS];
  if (typeof stored === "string") return stored;
  if (!legacyTraversal?.previous || legacyTraversal.pathname !== window.location.pathname) return null;

  // A Next.js refresh can replace custom history state after a traversal.
  const previous = legacyTraversal.previous;
  window.history.replaceState({ ...window.history.state, [LEGACY_PREVIOUS]: previous }, "");
  return previous;
}

// Older WebViews cannot inspect the previous entry. Annotate only pushes
// that the app initiated, leaving direct/external entries without a marker.
export function rememberLegacyPush(href: string) {
  if (browserNavigation()) return;
  const destination = new URL(href, window.location.href);
  const from = window.location.pathname;
  if (destination.origin === window.location.origin && destination.pathname !== from) {
    restoreLegacyPrevious();
    pendingLegacyPush = { from, to: destination.pathname };
  }
}

export function commitLegacyPush() {
  const push = pendingLegacyPush;
  pendingLegacyPush = null;
  if (push?.to !== window.location.pathname) return;
  legacyTraversal = null;
  window.history.replaceState({ ...window.history.state, [LEGACY_PREVIOUS]: push.from }, "");
}

function findPreviousNavigationUrl(navigation: BrowserNavigation): string | null {
  const index = navigation.currentEntry?.index ?? 0;
  if (index <= 0) return null;

  const entries = navigation.entries();
  const currentUrl = entries[index]?.url;
  for (let i = index - 1; i >= 0; i--) {
    const entry = entries[i];
    const state = entry?.getState?.() as Record<string, unknown> | undefined;
    if (state && typeof state[BACK_GUARD_KEY] === "string") continue;
    // Skip synthetic guard pushes on the exact same URL if getState is unavailable.
    if (entry?.url && entry.url === currentUrl) continue;
    return entry?.url ?? null;
  }
  return null;
}

export function previousAppPath(): string | null {
  const navigation = browserNavigation();
  const previousUrl = navigation
    ? findPreviousNavigationUrl(navigation)
    : restoreLegacyPrevious();
  if (typeof previousUrl !== "string" || !previousUrl) return null;

  const previous = new URL(previousUrl, window.location.origin);
  const pathname = stripLanguageFromPathname(previous.pathname);
  const segment = pathname.split("/")[1];
  return previous.origin === window.location.origin && !excludedRoutes.has(segment) ? pathname : null;
}
