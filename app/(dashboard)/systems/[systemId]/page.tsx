"use client";

import { TabPage } from "@/components/layout/TabPage";
import { BackLink } from "@/components/navigation/BackLink";
import { use } from "react";
import { useShareExpiry } from "@/lib/use-share-expiry";
import type { VisibleFriendMember } from "@/lib/friend-visibility";
import useSWR from "swr";
import { Layers } from "lucide-react";
import { GlassCard } from "@/components/glass/GlassCard";
import { Skeleton } from "@/components/ui/skeleton";
import { ErrorState } from "@/components/ui/ErrorState";
import DynamicAvatarImage from "@/components/ui/DynamicAvatarImage";
import { apiFetcher } from "@/lib/swr";
import { useLanguage } from "@/components/providers/LanguageProvider";

type FriendSystemData = {
  id: string;
  name: string;
  description?: string | null;
  avatarMode?: string;
  avatarEmoji?: string;
  avatarUrl?: string | null;
  sharedMembers?: VisibleFriendMember[];
  currentFront?: { members: { id: string; name: string; avatarUrl?: string | null; color?: string | null }[] } | null;
};

export default function ExternalSystemPage({
  params,
}: {
  params: Promise<{ systemId: string }>;
}) {
  const { systemId } = use(params);
  const { t } = useLanguage();
  const { data, isLoading, error, mutate, isValidating } = useSWR<FriendSystemData>(
    `/api/friends/${systemId}`,
    apiFetcher,
    { revalidateOnMount: true, dedupingInterval: 0, keepPreviousData: false, refreshInterval: 30_000 }
  );

  const currentShare = useShareExpiry(data?.sharedMembers ?? []);
  const visible = (data?.sharedMembers ?? []).filter(currentShare);
  const visibleIds = new Set(visible.map((member) => member.id));
  const front = (data?.currentFront?.members ?? []).filter((member) => visibleIds.has(member.id));

  if (error) {
    return (
      <TabPage className="px-4 pt-20">
        <ErrorState onRetry={() => mutate()} retrying={isValidating} />
      </TabPage>
    );
  }

  if (isLoading) {
    return (
      <TabPage busy className="px-4 pt-14">
        <Skeleton className="h-32 mb-4" />
        <Skeleton className="h-48 rounded-ios-lg" />
      </TabPage>
    );
  }

  if (!data) {
    return (
      <TabPage className="px-4 pt-20 text-center">
        <p className="text-muted-foreground">{t("systems.notFound")}</p>
      </TabPage>
    );
  }

  return (
    <TabPage className="pb-8">
      <div className="sticky top-0 z-40 glass border-b border-border/40 pt-[var(--safe-top)]">
        <div className="flex items-center px-4 h-11">
          <BackLink href="/friends" />
        </div>
      </div>

      <div className="pt-8 pb-5 px-4 flex flex-col items-center gap-3">
        {data.avatarMode === "url" && data.avatarUrl ? (
          <div className="w-28 h-28 rounded-full overflow-hidden shadow-ios-md">
            <DynamicAvatarImage
              src={data.avatarUrl}
              alt={data.name}
              className="w-full h-full object-cover"
            />
          </div>
        ) : (
          <div className="w-28 h-28 rounded-full bg-secondary flex items-center justify-center text-5xl shadow-ios-md">
            {data.avatarEmoji || "☀️"}
          </div>
        )}
        <h1 className="text-title-1 text-foreground">{data.name}</h1>
        {data.description && (
          <p className="text-body text-muted-foreground text-center max-w-xs">
            {data.description}
          </p>
        )}
      </div>

      {front.length > 0 && (
        <div className="px-4 mb-6">
          <p className="text-footnote font-semibold text-muted-foreground uppercase tracking-wide mb-2 px-1">
            {t("front.currentlyFronting")}
          </p>
          <GlassCard padding="none" className="overflow-hidden">
            {front.map((m) => (
              <div
                key={m.id}
                className="flex items-center gap-3 px-4 py-3 border-b border-border/50 last:border-0"
              >
                <div
                  className="w-10 h-10 rounded-full overflow-hidden flex items-center justify-center flex-shrink-0"
                  style={{ background: m.color ? `${m.color}22` : "#8E8E9322" }}
                >
                  {m.avatarUrl ? (
                    <DynamicAvatarImage
                      src={m.avatarUrl}
                      alt={m.name}
                      className="w-full h-full object-cover"
                    />
                  ) : (
                    <span
                      className="text-subheadline font-semibold"
                      style={{ color: m.color ?? "#8E8E93" }}
                    >
                      {m.name[0].toUpperCase()}
                    </span>
                  )}
                </div>
                <p className="flex-1 text-body font-semibold text-foreground truncate">
                  {m.name}
                </p>
                <Layers size={14} className="text-ios-green flex-shrink-0" />
              </div>
            ))}
          </GlassCard>
        </div>
      )}

      {visible.length > 0 && (
        <div className="px-4 mb-6">
          <p className="text-footnote font-semibold text-muted-foreground uppercase tracking-wide mb-2 px-1">
            {t("systems.sharedMembers")}
          </p>
          <GlassCard padding="none" className="overflow-hidden">
            {visible.map((m) => (
              <div
                key={m.id}
                className="flex items-center gap-3 px-4 py-3 border-b border-border/50 last:border-0"
              >
                <div
                  className="w-10 h-10 rounded-full overflow-hidden flex items-center justify-center flex-shrink-0"
                  style={{ background: m.color ? `${m.color}22` : "#8E8E9322" }}
                >
                  {m.avatarUrl ? (
                    <DynamicAvatarImage
                      src={m.avatarUrl}
                      alt={m.name}
                      className="w-full h-full object-cover"
                    />
                  ) : (
                    <span
                      className="text-subheadline font-semibold"
                      style={{ color: m.color ?? "#8E8E93" }}
                    >
                      {m.name[0].toUpperCase()}
                    </span>
                  )}
                </div>
                <div className="flex-1 min-w-0">
                  <p className="text-body font-semibold text-foreground truncate">
                    {m.name}
                  </p>
                  {m.description && <p className="text-footnote break-words">{m.description}</p>}
                  {(m.role || m.tags?.length > 0) && (
                    <p className="text-footnote text-muted-foreground break-words">{[m.role, ...(m.tags ?? [])].filter(Boolean).join(" · ")}</p>
                  )}
                  {m.pronouns && (
                    <p className="text-caption-1 text-muted-foreground truncate">
                      {m.pronouns}
                    </p>
                  )}
                </div>
              </div>
            ))}
          </GlassCard>
        </div>
      )}
    </TabPage>
  );
}
