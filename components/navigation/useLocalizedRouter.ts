"use client";

import { useCallback, useMemo } from "react";
import { useRouter } from "next/navigation";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { localizeNavigationHref } from "./localized-href";
import { previousAppPath, rememberLegacyPush } from "./browser-history";
import { skipBackCleanupForNavigation } from "./back-stack";

export function useLocalizedRouter() {
  const router = useRouter();
  const { language } = useLanguage();

  const push = useCallback(
    (href: string, options?: Parameters<typeof router.push>[1]) => {
      skipBackCleanupForNavigation();
      const localizedHref = localizeNavigationHref(href, language);
      rememberLegacyPush(localizedHref);
      return router.push(localizedHref, options);
    },
    [language, router]
  );
  const replace = useCallback(
    (href: string, options?: Parameters<typeof router.replace>[1]) => {
      skipBackCleanupForNavigation();
      return router.replace(localizeNavigationHref(href, language), options);
    },
    [language, router]
  );
  const prefetch = useCallback(
    (href: string, options?: Parameters<typeof router.prefetch>[1]) =>
      router.prefetch(localizeNavigationHref(href, language), options),
    [language, router]
  );

  const returnTo = useCallback((href: string, { refresh = false } = {}) => {
    if (previousAppPath() === href) {
      if (refresh) window.addEventListener("popstate", () => router.refresh(), { once: true });
      router.back();
      return;
    }
    replace(href);
    if (refresh) router.refresh();
  }, [replace, router]);

  return useMemo(
    () => ({ ...router, push, replace, prefetch, returnTo }),
    [prefetch, push, replace, returnTo, router]
  );
}
