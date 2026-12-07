"use client";

import { ChevronRight, Pin } from "lucide-react";
import useSWR from "swr";
import { LocalizedLink } from "@/components/navigation/LocalizedLink";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { apiFetcher } from "@/lib/swr";
import { pinCopy } from "./pin-copy";

export function PinnedHomeNote() {
  const { language, t } = useLanguage();
  const { data } = useSWR<{ id: string; title: string | null } | null>("/api/notes/pinned", apiFetcher);
  if (!data) return null;
  return (
    <LocalizedLink href={`/notes/${data.id}`} className="mt-2 flex min-h-12 items-center gap-3 rounded-ios-sm bg-secondary px-4 py-2 text-foreground focus-visible:outline-ios-blue">
      <Pin size={18} aria-hidden className="shrink-0 text-ios-blue" />
      <span className="min-w-0 flex-1">
        <span className="block text-caption-1 text-muted-foreground">{pinCopy[language].pinned}</span>
        <span className="block break-words text-body font-semibold">{data.title || t("notes.untitled")}</span>
      </span>
      <ChevronRight size={16} aria-hidden className="shrink-0 text-muted-foreground" />
    </LocalizedLink>
  );
}
