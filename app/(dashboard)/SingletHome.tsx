"use client";

import { ChevronRight, UserPlus } from "lucide-react";
import useSWR from "swr";
import { LargeTitle } from "@/components/layout/NavBar";
import { Sunrise } from "@/components/layout/Sunrise";
import { TabPage } from "@/components/layout/TabPage";
import { LocalizedLink as Link } from "@/components/navigation/LocalizedLink";
import { useListPosition } from "@/components/navigation/useListPosition";
import { useDashboardSystemId } from "@/components/providers/AccountTypeProvider";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { useShareExpiry } from "@/lib/use-share-expiry";
import { apiFetcher, swrKeys } from "@/lib/swr";

type FriendSummary = {
  account: { id: string; accountType: string };
  friends: {
    id: string;
    name: string;
    accountType: string;
    currentFront?: { members: { name: string; expiresAt?: string | null }[] } | null;
  }[];
  incomingRequests: unknown[];
};

export function SingletHome({ name }: { name: string }) {
  const { t, language } = useLanguage();
  const systemId = useDashboardSystemId();
  const { data, error, isLoading, mutate } = useSWR<FriendSummary>(swrKeys.friends, apiFetcher, {
    revalidateOnMount: true,
    keepPreviousData: false,
  });
  const { rememberPosition } = useListPosition("home", !isLoading);

  // A tab can remain open through a sign-in or an account type change.
  const summary = !error && systemId && data?.account?.id === systemId && data.account.accountType === "singlet" ? data : null;
  const friends = summary?.friends.slice(0, 5) ?? [];
  const currentShare = useShareExpiry(friends.flatMap((friend) => friend.currentFront?.members ?? []));
  const pending = summary?.incomingRequests.length ?? 0;
  return (
    <TabPage onClickCapture={rememberPosition} busy={isLoading} className="solara-tab-page mx-auto w-full max-w-3xl px-4 pb-4 pt-[max(3rem,var(--safe-top))] sm:px-8">
      <header className="mb-7 flex items-center justify-between gap-2 sm:mb-9">
        <LargeTitle className="min-w-0 text-balance px-0 py-0 [overflow-wrap:anywhere]">
          {t("home.greeting", { name })}
        </LargeTitle>
        <Sunrise className="w-[35%] max-w-60 shrink-0" />
      </header>
      {pending > 0 && (
        <Link href="/friends?tab=received" className="solara-link mb-4 flex min-h-12 items-center gap-2 font-semibold">
          {t("notifications.friendRequests")} ({new Intl.NumberFormat(language).format(pending)})
          <ChevronRight size={17} aria-hidden />
        </Link>
      )}
      <section aria-labelledby="singlet-friends">
        <header className="flex flex-wrap items-center justify-between gap-x-3 border-b border-border">
          <h2 id="singlet-friends" className="text-xl font-bold">{t("dashboard.yourFriends")}</h2>
          <Link
            href="/friends"
            aria-label={`${t("common.seeAll")} · ${t("nav.friends")}`}
            className="solara-link inline-flex min-h-12 items-center font-semibold"
          >
            {t("common.seeAll")}
          </Link>
        </header>
        {isLoading ? (
          <p className="py-4 text-muted-foreground" role="status">{t("common.loading")}</p>
        ) : error || !summary ? (
          <div className="flex flex-wrap items-center gap-3">
            <p role="alert">{t("common.loadError")}</p>
            <button className="solara-link min-h-12 font-semibold" onClick={() => void mutate()}>{t("common.retry")}</button>
          </div>
        ) : summary.friends.length ? (
          <ul className="divide-y divide-border border-b border-border">
            {friends.map((friend) => {
              const front = friend.accountType === "system"
                ? friend.currentFront?.members.filter(currentShare).map((member) => member.name)
                : undefined;
              return (
                <li key={friend.id}>
                  <Link href={`/systems/${friend.id}`} className="solara-row flex min-h-14 items-center justify-between gap-3 py-3">
                    <span className="min-w-0 [overflow-wrap:anywhere]">
                      <span className="block text-body font-bold">{friend.name}</span>
                      {front && front.length > 0 && (
                        <span className="mt-1 block text-subheadline text-muted-foreground">
                          {t("home.nowFronting")} · <strong className="text-foreground">{front.join(", ")}</strong>
                        </span>
                      )}
                    </span>
                    <ChevronRight className="shrink-0 text-muted-foreground" size={18} aria-hidden />
                  </Link>
                </li>
              );
            })}
          </ul>
        ) : (
          <p className="py-4 text-muted-foreground">{t("friends.noFriends")}</p>
        )}
        <Link href="/friends?invite=1" className="solara-link mt-2 inline-flex min-h-12 items-center gap-2 font-semibold">
          <UserPlus size={19} aria-hidden />
          {t("friends.addFriend")}
        </Link>
      </section>
    </TabPage>
  );
}
