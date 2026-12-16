"use client";

import { useContext, useEffect, useState } from "react";
import { useSession } from "next-auth/react";
import useSWR from "swr";
import { apiFetcher, swrKeys } from "@/lib/swr";
import { FrontAppearance } from "./ThemeProvider";
import {
  MEMBER_THEME_CHANGED, MEMBER_THEME_PREFIX, frontTheme, readMemberThemes,
  type MemberThemes, type ThemeFront,
} from "@/lib/member-theme";

export function useDeviceThemes() {
  const { data } = useSession();
  const account = data?.user?.id ?? "";
  const [snapshot, setSnapshot] = useState<{ account: string; themes: MemberThemes }>();
  useEffect(() => {
    let revision = 0;
    async function refresh() {
      if (!account) return;
      const current = ++revision;
      try {
        const themes = await readMemberThemes(window.localStorage, account);
        if (current === revision) setSnapshot({ account, themes });
      } catch {
        if (current === revision) setSnapshot(undefined);
      }
    }
    const changed = (event: StorageEvent) => {
      if (event.key === null || event.key.startsWith(MEMBER_THEME_PREFIX)) void refresh();
    };
    void refresh();
    window.addEventListener(MEMBER_THEME_CHANGED, refresh);
    window.addEventListener("storage", changed);
    return () => {
      revision++;
      window.removeEventListener(MEMBER_THEME_CHANGED, refresh);
      window.removeEventListener("storage", changed);
    };
  }, [account]);
  return { account, themes: snapshot?.account === account ? snapshot.themes : undefined };
}

export function MemberThemeRuntime({ systemId }: { systemId: string }) {
  const setOverride = useContext(FrontAppearance);
  const { account, themes } = useDeviceThemes();
  const enabled = account === systemId && themes && Object.keys(themes).length > 0;
  const { data, error } = useSWR<ThemeFront | null>(enabled ? swrKeys.front : null, apiFetcher, {
    refreshInterval: 30000, keepPreviousData: false,
  });

  useEffect(() => {
    let active = true;
    if (!enabled || !themes || error || !data) setOverride();
    else frontTheme(account, data, themes).then(
      (theme) => { if (active) setOverride(theme); },
      () => { if (active) setOverride(); },
    );
    return () => { active = false; };
  }, [account, themes, data, error, enabled, setOverride]);

  useEffect(() => () => setOverride(), [setOverride]);
  return null;
}
