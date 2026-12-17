"use client";

import { useEffect, useState, type ComponentProps } from "react";
import { ArrowLeft } from "lucide-react";
import { cn } from "@/lib/utils";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { LocalizedLink } from "./LocalizedLink";
import { previousAppPath } from "./browser-history";
import { useLocalizedRouter } from "./useLocalizedRouter";
import { useBackHandler } from "./useBackHandler";
import { skipBackCleanupForNavigation } from "./back-stack";

type BackLinkProps = Omit<ComponentProps<typeof LocalizedLink>, "children" | "replace" | "onNavigate"> & {
  label?: string;
};

export function BackLink({ label, className, ...props }: BackLinkProps) {
  const { t } = useLanguage();
  const router = useLocalizedRouter();
  const [needsFallback, setNeedsFallback] = useState(false);

  useEffect(() => {
    setNeedsFallback(previousAppPath() === null);
  }, []);

  useBackHandler(needsFallback, () => {
    router.replace(props.href);
  });

  return (
    <LocalizedLink
      {...props}
      replace
      className={cn("inline-flex items-center gap-1 min-h-11 min-w-11 text-ios-blue ios-press -ml-1 pr-2", className)}
      onNavigate={(event) => {
        skipBackCleanupForNavigation();
        if (needsFallback || previousAppPath() === null) return;
        event.preventDefault();
        window.history.back();
      }}
    >
      <ArrowLeft aria-hidden size={18} strokeWidth={2.5} />
      <span className="text-body">{label ?? t("common.back")}</span>
    </LocalizedLink>
  );
}
