"use client";

import { useId, useState } from "react";
import { LocalizedLink as Link } from "@/components/navigation/LocalizedLink";
import { usePathname } from "next/navigation";
import {
  Home,
  Users,
  Layers,
  Grid3X3,
  FileText,
  Bell,
  Settings,
} from "lucide-react";
import useSWR from "swr";
import { cn } from "@/lib/utils";
import { BottomSheet } from "@/components/glass/BottomSheet";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { useHaptics } from "@/lib/haptics";
import { stripLanguageFromPathname } from "@/lib/i18n";
import { apiFetcher, swrKeys } from "@/lib/swr";

function getCurrentRoute(pathname: string, href: string) {
  if (pathname === href) return "page";
  if (href !== "/" && pathname.startsWith(`${href}/`)) return "location";
  return undefined;
}

export function TabBar() {
  const pathname = stripLanguageFromPathname(usePathname() ?? "/");
  const [sheetOpen, setSheetOpen] = useState(false);
  const { language, t } = useLanguage();
  const { selection } = useHaptics();
  const moreBadgeId = useId();
  const notificationBadgeId = useId();

  const tabs = [
    { href: "/", icon: Home, label: t("nav.home") },
    { href: "/members", icon: Users, label: t("nav.members") },
    { href: "/front", icon: Layers, label: t("front.title") },
  ];

  const moreItems = [
    { href: "/friends", icon: Users, label: t("nav.friends") },
    { href: "/notes", icon: FileText, label: t("notes.title") },
    { href: "/notifications", icon: Bell, label: t("nav.notifications") },
    { href: "/settings", icon: Settings, label: t("nav.settings") },
  ];

  const { data: notifData } = useSWR<{ notifications: unknown[]; unreadCount: number }>(
    swrKeys.notifications,
    apiFetcher
  );
  const unreadCount = notifData?.unreadCount ?? 0;
  const unreadDescription = unreadCount > 0
    ? t("nav.unreadNotifications", { n: new Intl.NumberFormat(language).format(unreadCount) })
    : null;

  const isMoreActive = moreItems.some(({ href }) => getCurrentRoute(pathname, href));
  const isMemberEditor =
    pathname === "/members/new" || /^\/members\/[^/]+\/edit$/.test(pathname);

  if (isMemberEditor) return null;

  return (
    <>
      <div
        className="fixed left-1/2 -translate-x-1/2 z-50"
        style={{
          bottom: "calc(max(env(safe-area-inset-bottom, 0px), 12px) + 16px)",
        }}
      >
        <nav
          aria-label={t("nav.mobilePrimary")}
          className="glass-bar flex items-center gap-0.5 px-2 py-2 rounded-full shadow-ios-md dark:shadow-ios-dark"
          style={{ border: "1px solid var(--tabbar-border)" }}
        >
          {tabs.map(({ href, icon: Icon, label }) => {
            const current = getCurrentRoute(pathname, href);
            return (
              <Link
                key={href}
                href={href}
                prefetch
                aria-current={current}
                onPointerDown={() => { if (!current) selection(); }}
                className={cn(
                  "flex flex-col items-center gap-0.5 px-3.5 py-1.5 rounded-full ios-transition solara-pressable min-w-[58px]",
                  current
                    ? "text-ios-blue bg-ios-blue/12"
                    : "text-muted-foreground hover:text-foreground"
                )}
                style={{ ["--press-scale" as string]: "0.92" }}
              >
                <Icon
                  aria-hidden="true"
                  size={23}
                  strokeWidth={current ? 2.4 : 1.8}
                  className={cn("ios-transition", current && "scale-110")}
                />
                <span
                  className={cn(
                    "text-xs font-medium ios-transition",
                    current && "font-bold"
                  )}
                >
                  {label}
                </span>
              </Link>
            );
          })}

          <button
            type="button"
            onClick={() => setSheetOpen(true)}
            onPointerDown={() => selection()}
            aria-haspopup="dialog"
            aria-expanded={sheetOpen}
            aria-describedby={unreadDescription ? moreBadgeId : undefined}
            className={cn(
              "flex flex-col items-center gap-0.5 px-3.5 py-1.5 rounded-full ios-transition solara-pressable min-w-[58px]",
              isMoreActive
                ? "text-ios-blue bg-ios-blue/12"
                : "text-muted-foreground hover:text-foreground"
            )}
            style={{ ["--press-scale" as string]: "0.92" }}
          >
            <div className="relative" aria-hidden="true">
              <Grid3X3
                size={23}
                strokeWidth={isMoreActive ? 2.4 : 1.8}
                className={cn("ios-transition", isMoreActive && "scale-110")}
              />
              {unreadCount > 0 && (
                <span className="absolute -top-1 -right-1 min-w-[14px] h-[14px] bg-ios-red rounded-full flex items-center justify-center text-[9px] font-bold text-white px-0.5">
                  {unreadCount > 99 ? "99+" : unreadCount}
                </span>
              )}
            </div>
            <span
              className={cn(
                "text-xs font-medium ios-transition",
                isMoreActive && "font-bold"
              )}
            >
              {t("nav.more")}
            </span>
            {unreadDescription && <span hidden id={moreBadgeId}>{unreadDescription}</span>}
          </button>
        </nav>
      </div>

      <BottomSheet
        open={sheetOpen}
        onClose={() => setSheetOpen(false)}
        title={t("nav.more")}
      >
        <div className="grid grid-cols-2 gap-3">
          {moreItems.map(({ href, icon: Icon, label }) => {
            const showBadge = href === "/notifications" && unreadCount > 0;
            return (
              <Link
                key={href}
                href={href}
                prefetch
                aria-current={getCurrentRoute(pathname, href)}
                aria-describedby={showBadge ? notificationBadgeId : undefined}
                onClick={() => setSheetOpen(false)}
                className="rounded-ios-xl border border-border/50 bg-[var(--ios-bg-secondary)]/75 p-4 flex flex-col items-center gap-2.5 ios-press active:scale-95 ios-transition"
              >
                <div className="relative" aria-hidden="true">
                  <div className="w-12 h-12 rounded-ios flex items-center justify-center bg-ios-blue/10 text-ios-blue">
                    <Icon size={24} strokeWidth={2} />
                  </div>
                  {showBadge && (
                    <span className="absolute -top-1 -right-1 min-w-[16px] h-4 bg-ios-red rounded-full flex items-center justify-center text-[10px] font-bold text-white px-1">
                      {unreadCount > 99 ? "99+" : unreadCount}
                    </span>
                  )}
                </div>
                <span className="text-caption-1 font-semibold text-foreground text-center">
                  {label}
                </span>
                {showBadge && <span hidden id={notificationBadgeId}>{unreadDescription}</span>}
              </Link>
            );
          })}
        </div>
      </BottomSheet>
    </>
  );
}
