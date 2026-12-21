"use client";

import { TabPage } from "@/components/layout/TabPage";

import useSWR, { mutate } from "swr";
import { LocalizedLink as Link } from "@/components/navigation/LocalizedLink";
import { LoaderCircle, Plus, Search, Minus, Users } from "lucide-react";
import { useState, useMemo, useCallback, useRef, useEffect } from "react";
import { LargeTitle } from "@/components/layout/NavBar";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/skeleton";
import { EmptyState } from "@/components/ui/EmptyState";
import { ErrorState } from "@/components/ui/ErrorState";
import { apiFetcher, swrKeys } from "@/lib/swr";
import DynamicAvatarImage from "@/components/ui/DynamicAvatarImage";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { useToast } from "@/components/providers/ToastProvider";
import { useHaptics } from "@/lib/haptics";
import {
  createFrontSnapshotSignature,
  type FrontTier,
} from "@/lib/front";
import { commitFrontMutationToCache } from "@/lib/front-mutation-cache";
import { cn } from "@/lib/utils";
import { useAccountType, useDashboardSystemId } from "@/components/providers/AccountTypeProvider";
import { MemberSelection } from "@/components/members/MemberSelection";
import { filterMembers, selectedVisible, toggleVisible } from "@/components/members/selection";
import { useListPosition } from "@/components/navigation/useListPosition";
import { useBackHandler } from "@/components/navigation/useBackHandler";

type Member = {
  id: string;
  name: string;
  pronouns?: string | null;
  role?: string | null;
  tags: string[];
  color?: string | null;
  avatarUrl?: string | null;
};

type FrontEntry = {
  id: string;
  memberIds: string[];
  memberTiers?: Record<string, FrontTier>;
  note?: string | null;
  startedAt: string | number | Date;
};

export default function MembersPage() {
  const { t } = useLanguage();
  const systemId = useDashboardSystemId();
  const isSystem = useAccountType() === "system";
  const [checked, setChecked] = useState<Set<string> | null>(null);
  const selecting = isSystem && systemId && checked !== null;
  useBackHandler(Boolean(selecting), () => setChecked(null));
  const longPressTimerRef = useRef<number | null>(null);
  const pressOriginRef = useRef<{ x: number; y: number } | null>(null);
  const suppressClickIdRef = useRef<string | null>(null);

  const clearLongPress = useCallback(() => {
    if (longPressTimerRef.current !== null) {
      window.clearTimeout(longPressTimerRef.current);
      longPressTimerRef.current = null;
    }
    pressOriginRef.current = null;
  }, []);

  useEffect(() => clearLongPress, [clearLongPress]);
  const { showToast } = useToast();
  const {
    selection,
    success,
    error: errorHaptic,
  } = useHaptics();

  const { data, isLoading, error, mutate: mutateMembers, isValidating } = useSWR<{ data: Member[]; total: number }>(
    swrKeys.members,
    apiFetcher,
    { revalidateOnFocus: false, dedupingInterval: 30_000 }
  );
  const { data: currentFront, mutate: mutateFront } = useSWR<FrontEntry | null>(
    swrKeys.front,
    apiFetcher
  );

  const { filters: { search }, setFilters, rememberPosition } = useListPosition("members", Boolean(data));
  const [updating, setUpdating] = useState(false);
  const [updatingMemberId, setUpdatingMemberId] = useState<string | null>(null);

  const allMembers = useMemo(() => data?.data ?? [], [data]);

  const frontingSet = useMemo(
    () => new Set(currentFront?.memberIds ?? []),
    [currentFront]
  );
  const frontingIds = useMemo(
    () => currentFront?.memberIds ?? [],
    [currentFront]
  );
  const currentFrontSignature = useMemo(
    () => (currentFront ? createFrontSnapshotSignature(currentFront) : null),
    [currentFront]
  );
  const frontContextFor = useCallback(
    (memberIds: string[]) => ({
      memberIds,
      memberTiers: Object.fromEntries(
        Object.entries(currentFront?.memberTiers ?? {}).filter(([id]) =>
          memberIds.includes(id)
        )
      ),
      note: currentFront?.note ?? undefined,
      expectedFrontId: currentFront?.id ?? null,
      expectedFrontSignature: currentFrontSignature,
    }),
    [currentFront, currentFrontSignature]
  );

  const revalidateAfterFrontChange = useCallback(() => {
    void mutate(swrKeys.frontHistory);
  }, []);

  async function handleFrontConflict(response: Response) {
    if (response.status !== 409) return false;
    await mutateFront();
    void mutate(swrKeys.frontHistory);
    errorHaptic();
    showToast(t("front.editConflict"));
    return true;
  }

  async function toggleFrontMember(
    event: React.MouseEvent<HTMLButtonElement>,
    member: Member
  ) {
    event.stopPropagation();
    if (updating) return;
    selection();

    const wasFronting = frontingSet.has(member.id);
    const previousFront = currentFront ?? null;
    const nextMemberIds = wasFronting
      ? frontingIds.filter((id) => id !== member.id)
      : [...frontingIds, member.id];
    const nextTiers = Object.fromEntries(
      Object.entries(currentFront?.memberTiers ?? {}).filter(([id]) =>
        nextMemberIds.includes(id)
      )
    );
    const optimisticFront: FrontEntry | null =
      nextMemberIds.length === 0
        ? null
        : currentFront
          ? {
              ...currentFront,
              memberIds: nextMemberIds,
              memberTiers: nextTiers,
            }
          : {
              id: `optimistic-${member.id}`,
              memberIds: nextMemberIds,
              memberTiers: nextTiers,
              note: null,
              startedAt: new Date().toISOString(),
            };

    setUpdating(true);
    setUpdatingMemberId(member.id);
    await mutateFront(optimisticFront, { revalidate: false });

    try {
      if (nextMemberIds.length === 0) {
        const response = await fetch("/api/front", {
          method: "DELETE",
          credentials: "same-origin",
          headers: currentFrontSignature
            ? { "x-front-expected-signature": currentFrontSignature }
            : undefined,
        });
        if (await handleFrontConflict(response)) return;
        if (!response.ok) throw new Error("front_delete_failed");
        await mutateFront(null, { revalidate: false });
      } else {
        const response = await fetch("/api/front", {
          method: "POST",
          credentials: "same-origin",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(frontContextFor(nextMemberIds)),
        });
        if (await handleFrontConflict(response)) return;
        await commitFrontMutationToCache<FrontEntry>(
          response,
          (snapshot) => mutateFront(snapshot, { revalidate: false })
        );
      }
      revalidateAfterFrontChange();
      success();
      showToast(
        t(
          wasFronting ? "front.removedMember" : "front.addedMember",
          { name: member.name }
        ),
        "success"
      );
    } catch {
      await mutateFront(previousFront, { revalidate: false });
      errorHaptic();
      showToast(t("front.saveError"));
    } finally {
      setUpdating(false);
      setUpdatingMemberId(null);
    }
  }

  const filtered = useMemo(() => filterMembers(allMembers, search), [allMembers, search]);
  const selected = checked ? selectedVisible(checked, filtered) : [];

  function searchMembers(value: string) {
    if (checked) {
      const remaining = selectedVisible(checked, filterMembers(allMembers, value));
      setChecked(new Set(remaining.map(row => row.id)));
    }
    setFilters({ search: value, category: null });
  }

  function refreshAfterDeletion(deleted: Set<string>) {
    setChecked(null);
    if (!deleted.size) {
      void mutateMembers();
    } else {
      void mutateMembers(current => {
        if (!current) return current;
        const rows = current.data.filter(row => !deleted.has(row.id));
        return { data: rows, total: current.total - (current.data.length - rows.length) };
      });
    }
    void mutateFront();
    void mutate(swrKeys.frontHistory);
    void mutate(swrKeys.notes);
    void mutate(swrKeys.friends);
  }

  return (
    <TabPage busy={isLoading} className="solara-tab-page mx-auto w-full max-w-3xl sm:px-4 [overflow-anchor:none]" onClickCapture={rememberPosition}>
      {/* Keep the title's footprint so long-press never moves the rows under the pointer. */}
      <div className={selecting ? "sticky top-0 z-10 bg-background" : undefined}>
        <div className={cn("px-4 pt-[calc(3rem+var(--safe-top))] pb-3 flex flex-wrap items-center justify-between gap-x-3", selecting && "invisible")}>
          <LargeTitle className="px-0">{t("members.title")}</LargeTitle>
          <div className="mb-1 flex items-center gap-4">
            <Button asChild size="icon" className="h-12 w-12">
              <Link href="/members/new" aria-label={t("members.addMember")}>
                <Plus size={20} />
              </Link>
            </Button>
          </div>
        </div>
        {selecting && (
          <MemberSelection
            key={systemId}
            systemId={systemId}
            selected={selected}
            visibleCount={filtered.length}
            onSelectVisible={() => setChecked(toggleVisible(checked, filtered))}
            onCancel={() => setChecked(null)}
            onRefresh={refreshAfterDeletion}
          />
        )}
      </div>

      {/* Search */}
      <div className="px-4 mb-4 relative">
        <Search
          size={16}
          className="absolute left-7 top-1/2 -translate-y-1/2 text-muted-foreground pointer-events-none"
        />
        <Input
          type="search"
          aria-label={t("members.searchPlaceholder")}
          placeholder={t("members.searchPlaceholder")}
          value={search}
          onChange={(e) => searchMembers(e.target.value)}
          className="pl-9 placeholder:text-muted-foreground"
        />
      </div>

      {/* List */}
      <div className="px-4">
        <div className="border-y border-border">
          {error && !data ? (
            <ErrorState onRetry={() => mutateMembers()} retrying={isValidating} />
          ) : isLoading ? (
            <div className="p-4 flex flex-col gap-0">
              {[1, 2, 3, 4, 5].map((i) => (
                <div
                  key={i}
                  className="flex items-center gap-3 py-3 border-b border-border last:border-0"
                >
                  <Skeleton className="w-11 h-11 rounded-full flex-shrink-0" />
                  <div className="flex-1 flex flex-col gap-2">
                    <Skeleton className="h-4 w-28" />
                    <Skeleton className="h-3 w-20" />
                  </div>
                </div>
              ))}
            </div>
          ) : filtered.length === 0 ? (
            <EmptyState
              icon={Users}
              title={search ? t("members.noMembersFound") : t("members.noMembers")}
              description={search ? undefined : t("members.emptyDescription")}
              action={
                !search ? (
                  <Button asChild variant="outline" size="sm">
                    <Link href="/members/new">
                      <Plus size={16} />
                      {t("members.addMember")}
                    </Link>
                  </Button>
                ) : undefined
              }
            />
          ) : (
            filtered.map((member) => {
              const identity = (
                <>
                  <span
                    aria-hidden
                    className="w-11 h-11 rounded-full overflow-hidden flex items-center justify-center flex-shrink-0"
                    style={{ background: member.color ? `${member.color}22` : "#8E8E9322" }}
                  >
                    {member.avatarUrl ? (
                      <DynamicAvatarImage
                        src={member.avatarUrl}
                        alt=""
                        className="w-full h-full object-cover"
                      />
                    ) : (
                      <span className="text-body font-bold text-foreground">
                        {(member.name ?? "?")[0].toUpperCase()}
                      </span>
                    )}
                  </span>
                  <span className="flex-1 min-w-0">
                    <span className="block text-body font-semibold text-foreground truncate">
                      {member.name}
                    </span>
                    {member.pronouns && (
                      <span className="block text-sm text-muted-foreground truncate">
                        {member.pronouns}
                      </span>
                    )}
                  </span>
                  {member.color && (
                    <span
                      className="w-3 h-3 rounded-full flex-shrink-0"
                      style={{ background: member.color }}
                    />
                  )}
                </>
              );
              const rowClass = "flex items-center border-b border-border last:border-0 [content-visibility:auto] [contain-intrinsic-size:68px]";
              if (selecting) {
                return (
                  <div key={member.id} className={rowClass}>
                    <label className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 py-3 hover:bg-muted/50">
                      {identity}
                      <input
                        type="checkbox"
                        className="mx-3.5 size-5 shrink-0 accent-[var(--ios-blue)]"
                        checked={checked.has(member.id)}
                        onChange={() => {
                          selection();
                          const next = new Set(checked);
                          if (next.has(member.id)) next.delete(member.id);
                          else next.add(member.id);
                          setChecked(next);
                        }}
                      />
                    </label>
                  </div>
                );
              }
              const isFronting = frontingSet.has(member.id);
              return (
                <div
                  key={member.id}
                  className={rowClass}
                >
                  <Link
                    href={`/members/${member.id}`}
                    className="flex-1 flex items-center gap-3 pr-3 py-3 active:bg-muted/50 ios-transition min-w-0 solara-row solara-pressable select-none"
                    style={{ ["--press-scale" as string]: "0.99" }}
                    onPointerDown={(event) => {
                      if (!isSystem || !systemId || updating) return;
                      if (event.pointerType === "mouse" && event.button !== 0) return;
                      clearLongPress();
                      pressOriginRef.current = { x: event.clientX, y: event.clientY };
                      longPressTimerRef.current = window.setTimeout(() => {
                        longPressTimerRef.current = null;
                        pressOriginRef.current = null;
                        suppressClickIdRef.current = member.id;
                        selection();
                        setChecked(new Set([member.id]));
                      }, 450);
                    }}
                    onPointerMove={(event) => {
                      const origin = pressOriginRef.current;
                      if (!origin || longPressTimerRef.current === null) return;
                      if (Math.hypot(event.clientX - origin.x, event.clientY - origin.y) > 8) {
                        clearLongPress();
                      }
                    }}
                    onPointerUp={clearLongPress}
                    onPointerCancel={clearLongPress}
                    onPointerLeave={clearLongPress}
                    onClick={(event) => {
                      if (suppressClickIdRef.current === member.id) {
                        event.preventDefault();
                        suppressClickIdRef.current = null;
                      }
                    }}
                    onContextMenu={(event) => {
                      if (!isSystem || !systemId) return;
                      if (suppressClickIdRef.current === member.id || longPressTimerRef.current !== null) {
                        event.preventDefault();
                      }
                    }}
                  >
                    {identity}
                  </Link>

                  {/* Front action button */}
                  <button
                    onClick={(event) => toggleFrontMember(event, member)}
                    disabled={updating}
                    aria-label={t(
                      isFronting ? "front.removeNamedMember" : "front.addNamedMember", { name: member.name }
                    )}
                    className={cn(
                      "flex-shrink-0 w-12 h-12 rounded-ios-sm flex items-center justify-center ios-transition hover:bg-secondary",
                      isFronting
                        ? "solara-link bg-ios-blue/10 text-ios-blue"
                        : "text-muted-foreground",
                      updating && "disabled:opacity-50"
                    )}
                  >
                    {updatingMemberId === member.id ? (
                      <LoaderCircle size={17} className="animate-spin" />
                    ) : isFronting ? (
                      <Minus size={20} strokeWidth={2.25} aria-hidden />
                    ) : (
                      <Plus size={20} strokeWidth={2.25} aria-hidden />
                    )}
                  </button>
                </div>
              );
            })
          )}
        </div>
      </div>

    </TabPage>
  );
}
