"use client";

import { TabPage } from "@/components/layout/TabPage";

import useSWR from "swr";
import { LocalizedLink as Link } from "@/components/navigation/LocalizedLink";
import { Plus, FileText, Lock, Search } from "lucide-react";
import { useMemo } from "react";
import { LargeTitle } from "@/components/layout/NavBar";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/skeleton";
import { EmptyState } from "@/components/ui/EmptyState";
import { ErrorState } from "@/components/ui/ErrorState";
import { apiFetcher, swrKeys } from "@/lib/swr";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { useHaptics } from "@/lib/haptics";
import { cn } from "@/lib/utils";
import { normalizeSearchText } from "@/lib/search-text";
import { useHidePreviews } from "@/lib/use-hide-previews";
import { useListPosition } from "@/components/navigation/useListPosition";

type Note = {
  id: string;
  title: string | null;
  content: string;
  category: string | null;
  isPrivate?: number;
  updatedAt: string | number | Date;
};

function formatDate(value: string | number | Date, lang: string) {
  const d = new Date(value);
  return d.toLocaleDateString(lang, {
    day: "numeric",
    month: "short",
  });
}

export default function NotesPage() {
  const { t, language } = useLanguage();
  const hidePreviews = useHidePreviews();
  const { selection } = useHaptics();
  const { data, isLoading, error, mutate, isValidating } = useSWR<Note[]>(swrKeys.notes, apiFetcher);
  const { filters: { category: categoryFilter, search }, setFilters, rememberPosition } = useListPosition("notes", Boolean(data));
  const setCategoryFilter = (category: string | null) => setFilters((current) => ({ ...current, category }));
  const notes = useMemo(() => data ?? [], [data]);

  const categories = Array.from(new Set(notes.map((n) => n.category).filter(Boolean) as string[]));
  const filtered = useMemo(() => {
    const byCategory = categoryFilter
      ? notes.filter((n) => n.category === categoryFilter)
      : notes;
    const query = normalizeSearchText(search);
    if (!query) return byCategory;
    return byCategory.filter((n) =>
      normalizeSearchText(n.title).includes(query) ||
      normalizeSearchText(n.content).includes(query)
    );
  }, [notes, categoryFilter, search]);

  return (
    <TabPage busy={isLoading} className="solara-tab-page mx-auto w-full max-w-3xl sm:px-4 [overflow-anchor:none]" onClickCapture={rememberPosition}>
      <div className="px-4 pt-[max(3rem,var(--safe-top))] pb-3 flex flex-wrap items-center justify-between gap-x-3">
        <LargeTitle className="px-0">{t("notes.title")}</LargeTitle>
        <Button asChild size="icon" className="mb-1 h-12 w-12">
          <Link href="/notes/new" aria-label={t("notes.new")}>
            <Plus size={20} />
          </Link>
        </Button>
      </div>

      {/* Search */}
      {(notes.length > 0 || search) && (
        <div className="px-4 mb-3 relative">
          <Search
            size={16}
            className="absolute left-7 top-1/2 -translate-y-1/2 text-muted-foreground pointer-events-none"
          />
          <Input
            type="search"
            aria-label={t("notes.searchPlaceholder")}
            value={search}
            onChange={(e) => setFilters({ search: e.target.value, category: categoryFilter })}
            placeholder={t("notes.searchPlaceholder")}
            className="pl-9 placeholder:text-muted-foreground"
          />
        </div>
      )}

      {/* Category filter */}
      {categories.length > 0 && (
        <div className="px-4 flex gap-4 overflow-x-auto scrollbar-none">
          <button
            onClick={() => { selection(); setCategoryFilter(null); }}
            aria-pressed={categoryFilter === null}
            className={cn(
              "min-h-12 border-b-2 px-1 text-subheadline font-semibold whitespace-nowrap ios-press focus-visible:-outline-offset-2",
              categoryFilter === null
                ? "solara-link border-ios-blue text-ios-blue"
                : "border-transparent text-muted-foreground"
            )}
          >
            {t("common.all")}
          </button>
          {categories.map((cat) => (
            <button
              key={cat}
              onClick={() => { selection(); setCategoryFilter(cat); }}
              aria-pressed={categoryFilter === cat}
              className={cn(
                "min-h-12 border-b-2 px-1 text-subheadline font-semibold whitespace-nowrap ios-press focus-visible:-outline-offset-2",
                categoryFilter === cat
                  ? "solara-link border-ios-blue text-ios-blue"
                  : "border-transparent text-muted-foreground"
              )}
            >
              {cat}
            </button>
          ))}
        </div>
      )}

      <div className="px-4">
        <div className="border-y border-border">
          {error && !data ? (
            <ErrorState onRetry={() => mutate()} retrying={isValidating} />
          ) : isLoading ? (
            <div className="p-4 flex flex-col gap-3">
              {[1, 2, 3].map((i) => (
                <div key={i} className="flex flex-col gap-2">
                  <Skeleton className="h-4 w-2/3" />
                  <Skeleton className="h-3 w-full" />
                  <Skeleton className="h-3 w-3/4" />
                </div>
              ))}
            </div>
          ) : filtered.length === 0 ? (
            <EmptyState
              icon={FileText}
              title={search.trim()
                ? t("notes.noSearchResults", { query: search.trim() })
                : categoryFilter
                  ? t("notes.noNotesInCategory", { category: categoryFilter })
                  : t("notes.noNotes")}
              description={search.trim() ? undefined : t("notes.createFirst")}
              tint="var(--ios-teal)"
              action={search.trim() ? (
                <Button variant="outline" onClick={() => setFilters({ search: "", category: categoryFilter })}>
                  {t("notes.clearSearch")}
                </Button>
              ) : (
                <Button asChild variant="outline" size="sm">
                  <Link href="/notes/new">
                    <Plus size={16} />
                    {t("notes.new")}
                  </Link>
                </Button>
              )}
            />
          ) : (
            filtered.map((note) => (
              <Link
                key={note.id}
                href={`/notes/${note.id}`}
                className="flex flex-col gap-1.5 py-4 border-b border-border last:border-0 active:bg-muted/50 ios-transition solara-row solara-pressable"
                style={{ ["--press-scale" as string]: "0.99" }}
              >
                <div className="flex items-center justify-between gap-2">
                  <p className="text-body font-bold text-foreground truncate flex items-center gap-1.5">
                    {note.isPrivate ? <Lock size={14} className="shrink-0" aria-label={t("notes.private")} /> : null}
                    <span className="min-w-0 truncate">{note.title || t("notes.untitled")}</span>
                  </p>
                  <span className="text-sm text-muted-foreground flex-shrink-0">
                    {formatDate(note.updatedAt, language)}
                  </span>
                </div>
                {!hidePreviews && note.content && (
                  <p className="text-subheadline text-muted-foreground line-clamp-2">
                    {note.content}
                  </p>
                )}
                {note.category && (
                  <span className="solara-link self-start text-sm font-semibold text-ios-blue [overflow-wrap:anywhere]">
                    {note.category}
                  </span>
                )}
              </Link>
            ))
          )}
        </div>
      </div>
    </TabPage>
  );
}
