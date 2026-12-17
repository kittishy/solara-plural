"use client";

import Link from "next/link";
import type { ComponentProps } from "react";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { localizeNavigationHref } from "./localized-href";
import { rememberLegacyPush } from "./browser-history";
import { skipBackCleanupForNavigation } from "./back-stack";

export { localizeNavigationHref } from "./localized-href";

type LocalizedLinkProps = Omit<ComponentProps<typeof Link>, "href"> & {
  href: string;
};

export function LocalizedLink({ href, onNavigate, replace, ...props }: LocalizedLinkProps) {
  const { language } = useLanguage();
  const localizedHref = localizeNavigationHref(href, language);
  return (
    <Link
      {...props}
      href={localizedHref}
      replace={replace}
      onNavigate={onNavigate ?? (() => {
        skipBackCleanupForNavigation();
        if (!replace) rememberLegacyPush(localizedHref);
      })}
    />
  );
}
