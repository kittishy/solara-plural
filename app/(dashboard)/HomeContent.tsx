"use client";

import { TabPage } from "@/components/layout/TabPage";
import { useListPosition } from "@/components/navigation/useListPosition";

import { LocalizedLink as Link } from "@/components/navigation/LocalizedLink";
import { ArrowRight, BookOpen, FileText, Layers, Pencil, UserPlus, X } from "lucide-react";
import useSWR, { mutate } from "swr";
import { useState, useEffect, useMemo } from "react";
import { FrontNotePreview } from "@/components/front/FrontNotePreview";
import { PinnedHomeNote } from "@/components/notes/PinnedHomeNote";
import { LargeTitle } from "@/components/layout/NavBar";
import { Sunrise } from "@/components/layout/Sunrise";
import DynamicAvatarImage from "@/components/ui/DynamicAvatarImage";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { useToast } from "@/components/providers/ToastProvider";
import { useHaptics } from "@/lib/haptics";
import { parseStoredTags } from "@/lib/members/fields";
import {
  createFrontSnapshotSignature,
  TIER_CONFIG,
  type FrontTier,
} from "@/lib/front";
import { apiFetcher, swrKeys } from "@/lib/swr";

type FrontingMember = {
  id: string;
  name: string;
  pronouns: string | null;
  color: string | null;
  avatarUrl: string | null;
};

type RecentMember = {
  id: string;
  name: string;
  pronouns: string | null;
  color: string | null;
  avatarUrl: string | null;
  tags: string | null;
};

type CurrentFrontSnapshot = {
  id: string;
  memberIds: string[];
  memberTiers?: Record<string, FrontTier>;
  note?: string | null;
  startedAt: string;
} | null;

type Props = {
  systemName: string | undefined;
  memberCount: number;
  noteCount: number;
  friendCount: number;
  frontingMembers: FrontingMember[];
  recentMembers: RecentMember[];
  hasFrontHistory: boolean;
  currentFrontSnapshot: CurrentFrontSnapshot;
  renderedAt: string;
};

function MemberAvatar({ member, size = 40 }: { member: { name: string; color: string | null; avatarUrl: string | null }; size?: number }) {
  return (
    <div
      aria-hidden="true"
      className="rounded-full overflow-hidden flex items-center justify-center flex-shrink-0 bg-muted text-foreground"
      style={{ width: size, height: size, background: member.color ? `${member.color}22` : undefined }}
    >
      {member.avatarUrl ? (
        <DynamicAvatarImage src={member.avatarUrl} alt="" className="w-full h-full object-cover" />
      ) : (
        <span className="font-semibold" style={{ fontSize: size * 0.4 }}>
          {member.name.charAt(0).toUpperCase()}
        </span>
      )}
    </div>
  );
}

function QuickActionItem({
  icon: Icon,
  label,
  href,
}: {
  icon: React.ElementType;
  label: string;
  href: string;
}) {
  return (
    <Link
      href={href}
      className="solara-row group flex min-h-12 items-center gap-3 border-b border-border/70 px-1 py-2.5 md:min-h-14"
    >
      <Icon size={19} strokeWidth={1.75} aria-hidden="true" className="shrink-0 text-ios-blue" />
      <span className="min-w-0 flex-1 text-subheadline font-semibold">{label}</span>
      <ArrowRight size={17} aria-hidden="true" className="shrink-0 text-muted-foreground motion-safe:transition-transform motion-safe:group-focus-visible:translate-x-1 motion-safe:[@media(hover:hover)]:group-hover:translate-x-1" />
    </Link>
  );
}

export function HomeContent({
  systemName,
  memberCount: _memberCount,
  noteCount: _noteCount,
  friendCount: _friendCount,
  frontingMembers: initialFrontingMembers,
  recentMembers,
  hasFrontHistory,
  currentFrontSnapshot,
  renderedAt,
}: Props) {
  const { t, language } = useLanguage();
  useListPosition("home", true);
  const { showToast } = useToast();
  const {
    selection,
    warning,
    success,
    error: errorHaptic,
  } = useHaptics();
  const [updating, setUpdating] = useState(false);
  const [now, setNow] = useState(() => new Date(renderedAt).getTime());

  // Fetch current front entry client-side for interactive actions and live display.
  // `fallbackData` seeds SWR with the SSR snapshot so the first paint matches the
  // server render — no spinner flash, no layout shift on hydration.
  const { data: currentFront, mutate: mutateFront } = useSWR<CurrentFrontSnapshot>(
    swrKeys.front,
    apiFetcher,
    {
    fallbackData: currentFrontSnapshot,
    keepPreviousData: true,
    }
  );
  const { data: membersData } = useSWR<{ data: FrontingMember[] }>(
    swrKeys.members,
    apiFetcher,
    { keepPreviousData: true }
  );

  // Build a stable lookup map from the SSR snapshot so we can resolve member
  // details even after the SWR front entry updates with different IDs.
  const memberLookup = useMemo(
    () =>
      new Map(
        [
          ...recentMembers,
          ...initialFrontingMembers,
          ...(membersData?.data ?? []),
        ].map((member) => [member.id, member])
      ),
    [initialFrontingMembers, membersData?.data, recentMembers]
  );

  // Derive the displayed fronting list reactively from SWR.
  // Falls back to the SSR snapshot while SWR hydrates (currentFront === undefined).
  const frontingMembers = useMemo((): FrontingMember[] => {
    if (currentFront === undefined) return initialFrontingMembers;
    if (!currentFront?.memberIds?.length) return [];
    return currentFront.memberIds
      .map((id) => memberLookup.get(id))
      .filter(Boolean) as FrontingMember[];
  }, [currentFront, memberLookup, initialFrontingMembers]);

  const frontingIds = currentFront?.memberIds ?? [];
  const currentFrontSignature = useMemo(
    () => (currentFront ? createFrontSnapshotSignature(currentFront) : null),
    [currentFront]
  );

  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 60_000);
    return () => clearInterval(id);
  }, []);

  function formatFrontDuration(startedAt: string): string {
    const ms = now - new Date(startedAt).getTime();
    const totalMin = Math.floor(ms / 60_000);
    const hr = Math.floor(totalMin / 60);
    const min = totalMin % 60;
    if (hr > 0) return `${hr}h ${min}m`;
    if (min > 0) return `${min}m`;
    return "< 1m";
  }

  function formatStartTime(startedAt: string): string {
    return new Date(startedAt).toLocaleTimeString(language, { hour: "2-digit", minute: "2-digit" });
  }

  async function toggleMember(memberId: string) {
    if (updating) return;
    selection();
    setUpdating(true);
    const newIds = frontingIds.filter((id) => id !== memberId);
    // Optimistic: paint the new state immediately. SWR will reconcile with the
    // server response. If the request fails, the rollback flag below restores.
    const optimistic = newIds.length === 0
      ? null
      : currentFront
        ? { ...currentFront, memberIds: newIds }
        : null;
    try {
      await mutateFront(
        async () => {
          if (newIds.length === 0) {
            const res = await fetch("/api/front", {
              method: "DELETE",
              credentials: "same-origin",
              headers: currentFrontSignature
                ? { "x-front-expected-signature": currentFrontSignature }
                : undefined,
            });
            if (res.status === 409) throw new Error("front_conflict");
            if (!res.ok) throw new Error("front_delete_failed");
            return null;
          }
          const memberTiers = Object.fromEntries(
            Object.entries(currentFront?.memberTiers ?? {}).filter(([id]) =>
              newIds.includes(id)
            )
          );
          const res = await fetch("/api/front", {
            method: "POST",
            credentials: "same-origin",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({
              memberIds: newIds,
              memberTiers,
              note: currentFront?.note ?? undefined,
              expectedFrontId: currentFront?.id ?? null,
              expectedFrontSignature: currentFrontSignature,
            }),
          });
          // A failed write must throw so SWR rolls back the optimistic state
          // instead of leaving the wrong front list painted on screen.
          if (res.status === 409) throw new Error("front_conflict");
          if (!res.ok) throw new Error("front_save_failed");
          const json = await res.json().catch(() => null);
          return json?.data ?? optimistic;
        },
        { optimisticData: optimistic, rollbackOnError: true, revalidate: false }
      );
      void mutate(swrKeys.frontHistory);
      success();
      showToast(t("front.updated"), "success");
    } catch (error) {
      errorHaptic();
      if (error instanceof Error && error.message === "front_conflict") {
        await mutateFront();
        void mutate(swrKeys.frontHistory);
        showToast(t("front.editConflict"));
      } else {
        showToast(t("front.saveError"));
      }
    } finally {
      setUpdating(false);
    }
  }

  async function endFront() {
    if (updating) return;
    warning();
    setUpdating(true);
    try {
      await mutateFront(
        async () => {
          const res = await fetch("/api/front", {
            method: "DELETE",
            credentials: "same-origin",
            headers: currentFrontSignature
              ? { "x-front-expected-signature": currentFrontSignature }
              : undefined,
          });
          if (res.status === 409) throw new Error("front_conflict");
          if (!res.ok) throw new Error("front_end_failed");
          return null;
        },
        { optimisticData: null, rollbackOnError: true, revalidate: false }
      );
      void mutate(swrKeys.frontHistory);
      success();
      showToast(t("front.ended"), "success");
    } catch (error) {
      errorHaptic();
      if (error instanceof Error && error.message === "front_conflict") {
        await mutateFront();
        void mutate(swrKeys.frontHistory);
        showToast(t("front.editConflict"));
      } else {
        showToast(t("front.endError"));
      }
    } finally {
      setUpdating(false);
    }
  }

  return (
    <TabPage className="solara-tab-page mx-auto w-full max-w-5xl px-4 pb-4 pt-[max(3rem,var(--safe-top))] sm:px-6 sm:pt-14 lg:px-10">
      <header className="mb-5 flex items-end justify-between gap-3 sm:mb-7">
        <div className="min-w-0">
          <p className="break-words text-subheadline font-semibold text-muted-foreground">
            {t("home.greeting", { name: systemName ?? t("home.defaultName") })}
          </p>
          <LargeTitle className="px-0 pb-0 pt-1">{t("nav.home")}</LargeTitle>
        </div>
        <Sunrise className="w-[38%] max-w-60 shrink-0" />
      </header>

      <div className="grid items-start gap-x-8 gap-y-5 md:grid-cols-[minmax(0,3fr)_minmax(0,2fr)] md:gap-y-8 lg:gap-x-12">
        <div className="min-w-0">
          <section aria-labelledby="home-front-title" className="solara-surface rounded-ios-lg border border-border bg-card text-card-foreground">
            <header className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1 rounded-t-ios-lg bg-ios-blue/[0.045] px-4 py-3 sm:px-5">
              <div className="min-w-0">
                <h2 id="home-front-title" className="text-headline font-bold">
                  {t("home.nowFronting")}
                </h2>
                {currentFront?.startedAt && frontingMembers.length > 0 && (
                  <p className="mt-0.5 text-sm tabular-nums text-muted-foreground">
                    <time dateTime={currentFront.startedAt}>{formatStartTime(currentFront.startedAt)}</time>
                    {" · "}{formatFrontDuration(currentFront.startedAt)}
                  </p>
                )}
              </div>
              {frontingMembers.length > 0 && (
                <Link
                  href="/front"
                  className="inline-flex min-h-12 min-w-12 items-center gap-1.5 rounded-ios-sm text-subheadline font-semibold text-ios-blue hover:bg-ios-blue/10 sm:px-2"
                >
                  <Pencil size={16} aria-hidden="true" />
                  {t("front.editFront")}
                </Link>
              )}
            </header>
            {frontingMembers.length === 0 ? (
              <Link href="/front" className="solara-arrive solara-row flex min-h-12 items-center justify-between gap-3 border-t border-border/60 px-4 py-3 text-subheadline sm:px-5">
                {t("home.noOneFronting")}
                <ArrowRight size={17} aria-hidden="true" className="shrink-0 text-ios-blue" />
              </Link>
            ) : (
              <>
                <ul className="divide-y divide-border/60 border-t border-border/60">
                  {frontingMembers.map((member) => {
                    const tier = currentFront?.memberTiers?.[member.id];
                    const removeLabel = t("front.removeNamedMember", { name: member.name });
                    return (
                      <li key={member.id} className="solara-arrive flex items-center gap-2 px-4 py-2 sm:px-5">
                        <Link href={`/members/${member.id}`} className="solara-row flex min-h-12 min-w-0 flex-1 items-center gap-3 rounded-ios-sm">
                          <MemberAvatar member={member} size={44} />
                          <div className="min-w-0">
                            <p className="break-words text-headline font-bold leading-snug [overflow-wrap:anywhere]">{member.name}</p>
                            {(member.pronouns || tier) && (
                              <p className="mt-0.5 break-words text-sm text-muted-foreground">
                                {member.pronouns}
                                {member.pronouns && tier && " · "}
                                {tier && t(TIER_CONFIG[tier].labelKey as Parameters<typeof t>[0])}
                              </p>
                            )}
                          </div>
                        </Link>
                        <button
                          type="button"
                          onClick={() => toggleMember(member.id)}
                          disabled={updating}
                          className="flex h-12 w-12 shrink-0 items-center justify-center rounded-full text-muted-foreground hover:bg-muted hover:text-foreground disabled:opacity-50"
                          title={removeLabel}
                          aria-label={removeLabel}
                        >
                          <X size={17} aria-hidden="true" />
                        </button>
                      </li>
                    );
                  })}
                </ul>
                {currentFront?.note && (
                  <div className="border-t border-border/60 px-4 py-3 sm:px-5">
                    <FrontNotePreview note={currentFront.note} />
                  </div>
                )}
                <footer className="flex justify-end border-t border-border/60 px-3">
                  <button
                    type="button"
                    onClick={endFront}
                    disabled={updating}
                    className="min-h-12 rounded-ios-sm px-2 text-sm font-semibold text-muted-foreground hover:text-destructive disabled:opacity-50"
                  >
                    {t("front.endFront")}
                  </button>
                </footer>
              </>
            )}
          </section>
          <PinnedHomeNote />
        </div>

        <nav aria-label={t("dashboard.quickActions")} className="min-w-0 md:pt-3">
          <h2 className="pb-1 text-headline font-bold md:pb-3">{t("dashboard.quickActions")}</h2>
          <QuickActionItem icon={BookOpen} label={language === "en" ? "Continuity" : language === "es" ? "Continuidad" : "Continuidade"} href="/continuity" />
          <QuickActionItem icon={Layers} label={t("nav.front")} href="/front" />
          <QuickActionItem icon={FileText} label={t("nav.notes")} href="/notes" />
          <QuickActionItem icon={UserPlus} label={t("members.addMember")} href="/members/new" />
        </nav>

        <section aria-labelledby="home-recent-title" className="min-w-0 md:col-span-2">
          <header className="flex flex-wrap items-center justify-between gap-x-3">
            <h2 id="home-recent-title" className="text-headline font-bold">
              {hasFrontHistory ? t("home.recentlyFronted") : t("home.recentMembers")}
            </h2>
            <Link href="/members" className="solara-link inline-flex min-h-12 items-center px-1 text-subheadline font-semibold text-ios-blue hover:underline">
              {t("common.seeAll")}
            </Link>
          </header>
          {recentMembers.length === 0 ? (
            <Link href="/members/new" className="flex min-h-12 items-center border-t border-border/60 py-3 text-subheadline text-muted-foreground hover:text-foreground">
              {t("home.noMembers")}
            </Link>
          ) : (
            <ul className="divide-y divide-border/60 border-t border-border/60 md:grid md:grid-cols-5 md:gap-2 md:divide-y-0 md:pt-2">
              {recentMembers.map((member) => {
                const detail = member.pronouns || parseStoredTags(member.tags).slice(0, 2).join(" · ");
                return (
                  <li key={member.id}>
                    <Link href={`/members/${member.id}`} className="solara-row flex min-h-12 items-center gap-3 rounded-ios-sm px-1 py-2.5 md:gap-2">
                      <MemberAvatar member={member} size={36} />
                      <div className="min-w-0">
                        <p className="break-words text-body font-semibold [overflow-wrap:anywhere]">{member.name}</p>
                        {detail && <p className="break-words text-sm text-muted-foreground">{detail}</p>}
                      </div>
                    </Link>
                  </li>
                );
              })}
            </ul>
          )}
        </section>
      </div>
    </TabPage>
  );
}
