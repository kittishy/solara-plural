"use client";

import { useLayoutEffect, useState, type MouseEvent } from "react";
import { useSession } from "next-auth/react";
import { currentNavigationKey, legacyListEntryKey, LIST_ENTRY_KEY } from "./browser-history";

const EMPTY_FILTERS = { search: "", category: null as string | null };
const positions = new Map<string, {
  accountId: string;
  list: string;
  filters: typeof EMPTY_FILTERS;
  scrollY: number;
}>();

export function useListPosition(list: "members" | "notes" | "friends" | "front" | "settings", ready: boolean) {
  const accountId = useSession().data?.user?.id;
  const [filters, setFilters] = useState(EMPTY_FILTERS);
  const [restoreScroll, setRestoreScroll] = useState<number | null>(null);

  useLayoutEffect(() => {
    const entryId = currentNavigationKey() ?? legacyListEntryKey();
    const position = entryId ? positions.get(entryId) : undefined;
    const matches = position?.accountId === accountId && position?.list === list;
    setFilters(matches ? position.filters : EMPTY_FILTERS);
    setRestoreScroll(matches ? position.scrollY : null);
  }, [accountId, list]);

  useLayoutEffect(() => {
    if (!ready || restoreScroll === null) return;
    const frame = window.requestAnimationFrame(() => {
      window.scrollTo({ top: restoreScroll, behavior: "instant" });
      setRestoreScroll(null);
    });
    return () => window.cancelAnimationFrame(frame);
  }, [ready, restoreScroll]);

  function rememberPosition(event: MouseEvent<HTMLElement>) {
    if (!accountId || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    const anchor = event.target instanceof Element ? event.target.closest<HTMLAnchorElement>("a[href]") : null;
    if (!anchor || anchor.target || anchor.origin !== window.location.origin || anchor.pathname === window.location.pathname) return;

    const navigationKey = currentNavigationKey();
    const entryId = navigationKey ?? legacyListEntryKey() ?? window.crypto.randomUUID();
    if (!navigationKey) {
      window.history.replaceState({ ...window.history.state, [LIST_ENTRY_KEY]: entryId }, "");
    }
    // Keep private filter text in this tab's memory, outside the URL and browser storage.
    positions.delete(entryId);
    positions.set(entryId, { accountId, list, filters, scrollY: window.scrollY });
    if (positions.size > 30) {
      const oldest = positions.keys().next();
      if (!oldest.done) positions.delete(oldest.value);
    }
  }

  return { filters, setFilters, rememberPosition };
}
