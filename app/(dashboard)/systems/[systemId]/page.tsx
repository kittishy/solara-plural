"use client";

import { TabPage } from "@/components/layout/TabPage";
import { BackLink } from "@/components/navigation/BackLink";
import { use, useState } from "react";
import { SharedProfiles } from "@/components/friends/SharedProfiles";
import { useDashboardSystemId } from "@/components/providers/AccountTypeProvider";
import type { VisibleFriendMember } from "@/lib/friend-visibility";
import useSWR from "swr";

import { Skeleton } from "@/components/ui/skeleton";
import { ErrorState } from "@/components/ui/ErrorState";
import DynamicAvatarImage from "@/components/ui/DynamicAvatarImage";
import { apiFetcher } from "@/lib/swr";
import { useLanguage } from "@/components/providers/LanguageProvider";

type FriendSystemData = {
  viewerId: string;
  id: string;
  name: string;
  accountType: string;
  description?: string | null;
  avatarMode?: string;
  avatarEmoji?: string;
  avatarUrl?: string | null;
  sharedMembers?: VisibleFriendMember[];
  currentFront?: {
    members: {
      id: string;
      name: string;
      avatarUrl?: string | null;
      color?: string | null;
    }[];
  } | null;
};

export default function ExternalSystemPage({
  params,
}: {
  params: Promise<{ systemId: string }>;
}) {
  const { systemId } = use(params);
  const { t } = useLanguage();
  const owner = useDashboardSystemId();
  const [verified, setVerified] = useState<{
    owner: string | undefined;
    systemId: string;
  } | null>(null);
  const { data, isLoading, error, mutate, isValidating } =
    useSWR<FriendSystemData>(
      "/api/friends/" + encodeURIComponent(systemId),
      apiFetcher,
      {
        revalidateOnMount: true,
        dedupingInterval: 0,
        keepPreviousData: false,
        refreshInterval: 30_000,
        onSuccess: () => setVerified({ owner, systemId }),
      },
    );

  if (error || (!isLoading && owner && data?.viewerId !== owner)) {
    return (
      <TabPage className="px-4 pt-20">
        <BackLink href="/friends" className="solara-link min-h-12" />
        <ErrorState onRetry={() => mutate()} retrying={isValidating} />
      </TabPage>
    );
  }

  if (
    isLoading ||
    verified?.owner !== owner ||
    verified?.systemId !== systemId
  ) {
    return (
      <TabPage busy className="px-4 pt-14">
        <Skeleton className="h-32 mb-4" />
        <Skeleton className="h-48 rounded-ios-lg" />
      </TabPage>
    );
  }

  if (!data || data.id !== systemId) {
    return (
      <TabPage className="px-4 pt-20 text-center">
        <BackLink href="/friends" className="solara-link min-h-12" />
        <p className="text-muted-foreground">{t("systems.notFound")}</p>
      </TabPage>
    );
  }

  return (
    <TabPage className="mx-auto w-full max-w-2xl px-4 pb-8 pt-[var(--safe-top)] sm:px-6">
      <BackLink href="/friends" className="solara-link min-h-12" />
      <header className="mb-6 grid grid-cols-[auto_minmax(0,1fr)] items-center gap-3 pt-3 [overflow-wrap:anywhere]">
        <div
          className="flex size-16 sm:size-20 shrink-0 items-center justify-center overflow-hidden rounded-full bg-secondary text-4xl"
          aria-hidden
        >
          {data.avatarMode === "url" && data.avatarUrl ? (
            <DynamicAvatarImage
              src={data.avatarUrl}
              alt=""
              className="size-full object-cover"
            />
          ) : (
            data.avatarEmoji || Array.from(data.name)[0]
          )}
        </div>
        <h1 className="text-title-1 font-bold">{data.name}</h1>
        {data.description && (
          <p className="col-span-full max-w-prose whitespace-pre-wrap text-body">
            {data.description}
          </p>
        )}
      </header>
      {data.accountType === "system" && (
        <SharedProfiles
          key={systemId}
          members={data.sharedMembers ?? []}
          frontIds={data.currentFront?.members.map((m) => m.id) ?? []}
        />
      )}
    </TabPage>
  );
}
