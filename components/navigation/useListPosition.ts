"use client";

import { useContext, useLayoutEffect, useRef, useState, type MouseEvent } from "react";
import { TabPositions, type ListPosition, type TabName } from "./TabPositions";
import { useSession } from "next-auth/react";
import { currentNavigationKey, legacyListEntryKey, LIST_ENTRY_KEY } from "./browser-history";

const EMPTY_FILTERS = { search: "", category: null as string | null };
const positions = new Map<string, ListPosition>();

export function useListPosition(list: TabName, ready: boolean) {
  const tabs = useContext(TabPositions);
  const accountId = useSession().data?.user?.id;
  const [filters, setFilters] = useState(EMPTY_FILTERS);
  const [restoreScroll, setRestoreScroll] = useState<number | null>(null);
  const latest = useRef({ filters, ready });

  useLayoutEffect(() => {
    latest.current = { filters, ready: ready && restoreScroll === null };
  }, [filters, ready, restoreScroll]);

  useLayoutEffect(() => {
    const entryId = currentNavigationKey() ?? legacyListEntryKey();
    const position = (entryId ? positions.get(entryId) : undefined) ?? tabs?.get(list);
    const matches = position?.accountId === accountId && position?.list === list;
    // Until restoration commits, even an immediate remount must keep the
    // saved offset instead of overwriting it with the initial viewport.
    if (matches) latest.current.ready = false;
    setFilters(matches ? position.filters : EMPTY_FILTERS);
    setRestoreScroll(matches ? position.scrollY : null);
    // Capture before Next scrolls the incoming route. A tab-bar click is
    // outside the list, so rememberPosition cannot see it.
    return () => {
      if (!accountId || !latest.current.ready) return;
      tabs?.set(list, { accountId, list, filters: latest.current.filters, scrollY: window.scrollY });
    };
  }, [accountId, list, tabs]);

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
