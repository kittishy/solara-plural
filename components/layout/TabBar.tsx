"use client";

import { startTransition, useId, useOptimistic, useState } from "react";
import { useLocalizedRouter } from "@/components/navigation/useLocalizedRouter";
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

const tabClass = "solara-tab relative flex min-h-12 min-w-0 flex-col items-center justify-center gap-0.5 rounded-full py-1.5 text-xs font-bold solara-pressable md:flex-row md:gap-2 md:text-sm";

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

  const router = useLocalizedRouter();
  const onMoreRoute = moreItems.some(({ href }) => getCurrentRoute(pathname, href));
  const routeIndex = onMoreRoute ? tabs.length : tabs.findIndex(({ href }) => getCurrentRoute(pathname, href));
  const [target, selectTab] = useOptimistic(routeIndex);
  const selected = sheetOpen ? tabs.length : target;
  const isMoreActive = selected === tabs.length;

  // Paint the selection immediately. React reconciles it with the actual
  // route when navigation completes, fails or is superseded.
  function navigate(href: string, index: number) {
    setSheetOpen(false);
    // Only reselect the exact page. From a profile the tab still opens its list.
    if (pathname === href && target === index) {
      const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
      window.scrollTo({ top: 0, behavior: reduced ? "instant" : "smooth" });
      return;
    }
    startTransition(() => {
      selectTab(index);
      router.push(href);
    });
  }

  const isMemberEditor =
    pathname === "/members/new" || /^\/members\/[^/]+\/edit$/.test(pathname);

  if (isMemberEditor) return null;

  return (
    <>
      <div
        className="fixed left-1/2 z-50 w-[calc(100%-24px)] max-w-[360px] -translate-x-1/2 md:max-w-[520px]"
        style={{
          bottom: "calc(max(env(safe-area-inset-bottom, 0px), 12px) + 16px)",
        }}
      >
        <nav
          aria-label={t("nav.mobilePrimary")}
          className="glass-bar solara-tabs rounded-full shadow-ios-md dark:shadow-ios-dark"
          style={{ border: "1px solid var(--tabbar-border)" }}
        >
          {selected >= 0 && (
            <span
              aria-hidden="true"
              className="solara-tab-marker"
              style={{ transform: `translateX(${selected * 100}%)` }}
            />
          )}
          {tabs.map(({ href, icon: Icon, label }, index) => {
            const current = getCurrentRoute(pathname, href);
            return (
              <Link
                key={href}
                href={href}
                prefetch={current !== "page"}
                onNavigate={(event) => {
                  event.preventDefault();
                  navigate(href, index);
                }}
                aria-current={current}
                onPointerDown={() => { if (!current) selection(); }}
                className={cn(tabClass, selected === index ? "text-ios-blue" : "text-muted-foreground")}
              >
                <Icon
                  aria-hidden="true"
                  size={23}
                  strokeWidth={selected === index ? 2.4 : 1.8}
                />
                <span>{label}</span>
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
            className={cn(tabClass, isMoreActive ? "text-ios-blue" : "text-muted-foreground")}
          >
            <div className="relative" aria-hidden="true">
              <Grid3X3
                size={23}
                strokeWidth={isMoreActive ? 2.4 : 1.8}
              />
              {unreadCount > 0 && (
                <span className="absolute -top-1 -right-1 min-w-[14px] h-[14px] bg-ios-red rounded-full flex items-center justify-center text-[9px] font-bold text-white px-0.5">
                  {unreadCount > 99 ? "99+" : unreadCount}
                </span>
              )}
            </div>
            <span>{t("nav.more")}</span>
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
                prefetch={pathname !== href}
                aria-current={getCurrentRoute(pathname, href)}
                aria-describedby={showBadge ? notificationBadgeId : undefined}
                onNavigate={(event) => {
                  event.preventDefault();
                  navigate(href, tabs.length);
                }}
                className="solara-row rounded-ios-xl border border-border/50 bg-[var(--ios-bg-secondary)]/75 p-4 flex flex-col items-center gap-2.5 ios-press active:scale-95 ios-transition"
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
                <span className="text-sm font-semibold text-foreground text-center [overflow-wrap:anywhere]">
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
