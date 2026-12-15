"use client";

import { TabPage } from "@/components/layout/TabPage";
import { useListPosition } from "@/components/navigation/useListPosition";

import useSWR from "swr";
import { useState } from "react";
import { Bell, Check, CheckCheck, Settings } from "lucide-react";
import { LargeTitle } from "@/components/layout/NavBar";
import { GlassCard } from "@/components/glass/GlassCard";
import { Button, buttonVariants } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import { EmptyState } from "@/components/ui/EmptyState";
import { ErrorState } from "@/components/ui/ErrorState";
import { apiFetcher, swrKeys } from "@/lib/swr";
import { LocalizedLink } from "@/components/navigation/LocalizedLink";
import { cn } from "@/lib/utils";
import { useHaptics } from "@/lib/haptics";
import { useLanguage } from "@/components/providers/LanguageProvider";

type Notification = {
  id: string;
  type: string;
  title: string;
  body: string | null;
  data: Record<string, unknown>;
  readAt: string | number | Date | null;
  createdAt: string | number | Date;
};

type NotificationsPayload = {
  notifications: Notification[];
  unreadCount: number;
};

export default function NotificationsPage() {
  const { t } = useLanguage();
  const { selection, success, error: errorHaptic } = useHaptics();

  function formatRelative(value: string | number | Date) {
    const ms = Date.now() - new Date(value).getTime();
    const sec = Math.floor(ms / 1000);
    const min = Math.floor(sec / 60);
    const hr = Math.floor(min / 60);
    const day = Math.floor(hr / 24);
    if (day > 0) return `${day}d`;
    if (hr > 0) return `${hr}h`;
    if (min > 0) return `${min}min`;
    return t("notifications.timeNow");
  }
  const { data, isLoading, error, mutate: mutateNotifications, isValidating } = useSWR<NotificationsPayload>(
    swrKeys.notifications,
    apiFetcher
  );

  useListPosition("notifications", Boolean(data));
  const [marking, setMarking] = useState(false);
  const [markError, setMarkError] = useState(false);

  async function markRead(id?: string) {
    if (marking || !data) return;
    selection();
    setMarking(true);
    setMarkError(false);
    const now = new Date().toISOString();

    try {
      await mutateNotifications(async () => {
        const response = id
          ? await fetch(`/api/notifications/${id}`, {
              method: "PATCH",
              credentials: "same-origin",
              headers: { "Content-Type": "application/json" },
              body: JSON.stringify({ read: true }),
            })
          : await fetch("/api/notifications/read-all", {
              method: "POST",
              credentials: "same-origin",
            });
        if (!response.ok) throw new Error("notification_read_failed");
        return undefined;
      }, {
        optimisticData: (current = data) => {
          const unread = id && current.notifications.some((item) => item.id === id && !item.readAt);
          return {
            notifications: current.notifications.map((item) =>
              !item.readAt && (!id || id === item.id) ? { ...item, readAt: now } : item
            ),
            unreadCount: id ? Math.max(0, current.unreadCount - Number(Boolean(unread))) : 0,
          };
        },
        populateCache: false,
        rollbackOnError: true,
      });
      if (!id) success();
    } catch {
      setMarkError(true);
      errorHaptic();
    } finally {
      setMarking(false);
    }
  }

  const notifications = data?.notifications ?? [];
  const unreadCount = data?.unreadCount ?? 0;

  return (
    <TabPage busy={isLoading} className="solara-tab-page mx-auto w-full max-w-3xl sm:px-4">
      <div className="flex items-end justify-between gap-3 px-4 pt-14 pb-4">
        <LargeTitle className="px-0">{t("notifications.title")}</LargeTitle>
        <LocalizedLink
          href="/settings/notifications"
          aria-label={t("notifications.settingsLink")}
          className={cn(buttonVariants({ variant: "ghost", size: "icon" }), "min-h-11 min-w-11 shrink-0")}
        >
          <Settings aria-hidden size={20} />
        </LocalizedLink>
      </div>

      {markError && (
        <p role="alert" className="px-4 mb-4 text-subheadline text-ios-red">
          {t("notifications.markFailed")}
        </p>
      )}
      {/* Mark all read */}
      {unreadCount > 0 && (
        <div className="px-4 mb-4">
          <Button
            variant="secondary"
            size="sm"
            onClick={() => void markRead()}
            disabled={marking}
            className="w-full"
          >
            <CheckCheck aria-hidden size={16} />
            {t("notifications.markAllRead", { n: unreadCount })}
          </Button>
        </div>
      )}

      {/* List */}
      <div className="px-4">
        <GlassCard padding="none" className="overflow-hidden">
          {error && !data ? (
            <ErrorState onRetry={() => mutateNotifications()} retrying={isValidating} />
          ) : isLoading ? (
            <div className="p-4 flex flex-col gap-3">
              {[1, 2, 3].map((i) => (
                <div key={i} className="flex gap-3">
                  <Skeleton className="w-10 h-10 rounded-full" />
                  <div className="flex-1 flex flex-col gap-2">
                    <Skeleton className="h-4 w-3/4" />
                    <Skeleton className="h-3 w-full" />
                  </div>
                </div>
              ))}
            </div>
          ) : notifications.length === 0 ? (
            <EmptyState icon={Bell} title={t("notifications.empty")} tint="var(--ios-indigo)" />
          ) : (
            <ul>
              {notifications.map((item) => (
                <li key={item.id} className="border-b border-border/50 last:border-0">
                  <div className={cn("flex items-start gap-3 p-4", !item.readAt && "bg-ios-blue/5")}>
                    <span
                      aria-hidden
                      className={cn(
                        "w-2 h-2 rounded-full mt-2 shrink-0",
                        !item.readAt && "bg-ios-blue"
                      )}
                    />
                    <div className="flex-1 min-w-0">
                      <div className="flex flex-wrap items-baseline justify-between gap-x-2">
                        <p className="text-body font-semibold text-foreground">{item.title}</p>
                        <span className="text-caption-1 text-muted-foreground">{formatRelative(item.createdAt)}</span>
                      </div>
                      {item.body && (
                        <p className="text-subheadline text-muted-foreground mt-0.5">{item.body}</p>
                      )}
                    </div>
                    {!item.readAt && (
                      <Button
                        variant="ghost"
                        size="icon"
                        className="-my-2 min-h-11 min-w-11 shrink-0"
                        aria-label={t("notifications.markReadFor", { title: item.title })}
                        disabled={marking}
                        onClick={() => void markRead(item.id)}
                      >
                        <Check aria-hidden size={18} className="text-ios-blue" />
                      </Button>
                    )}
                  </div>
                </li>
              ))}
            </ul>
          )}
        </GlassCard>
      </div>
    </TabPage>
  );
}
