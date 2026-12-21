"use client";

import { startTransition, useId, useOptimistic, useState } from "react";
import { useLocalizedRouter } from "@/components/navigation/useLocalizedRouter";
import { LocalizedLink as Link } from "@/components/navigation/LocalizedLink";
import { skipBackCleanupForNavigation } from "@/components/navigation/back-stack";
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
import { useAccountType } from "@/components/providers/AccountTypeProvider";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { useHaptics } from "@/lib/haptics";
import { stripLanguageFromPathname } from "@/lib/i18n";
import { apiFetcher, swrKeys } from "@/lib/swr";

function getCurrentRoute(pathname: string, href: string) {
  if (pathname === href) return "page";
  if (href === "/friends" && pathname.startsWith("/systems/")) return "location";
  if (href !== "/" && pathname.startsWith(`${href}/`)) return "location";
  return undefined;
}

const tabClass = "solara-tab relative flex min-h-14 min-w-0 flex-col items-center justify-center gap-1 py-2 text-xs font-semibold [overflow-wrap:anywhere] solara-pressable md:flex-row md:gap-2 md:text-sm";

export function TabBar() {
  const pathname = stripLanguageFromPathname(usePathname() ?? "/");
  const [sheetOpen, setSheetOpen] = useState(false);
  const { language, t } = useLanguage();
  const { selection } = useHaptics();
  const moreBadgeId = useId();
  const notificationBadgeId = useId();

  const singlet = useAccountType() === "singlet";
  const home = { href: "/", icon: Home, label: t("nav.home") };
  const friends = { href: "/friends", icon: Users, label: t("nav.friends") };
  const notifications = { href: "/notifications", icon: Bell, label: t("nav.notifications") };
  const settings = { href: "/settings", icon: Settings, label: t("nav.settings") };
  const tabs = singlet ? [home, friends, notifications, settings] : [
    home,
    { href: "/members", icon: Users, label: t("nav.members") },
    { href: "/front", icon: Layers, label: t("front.title") },
  ];

  const moreItems = singlet ? [] : [
    friends,
    { href: "/notes", icon: FileText, label: t("notes.title") },
    notifications,
    settings,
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
    if (pathname === href && target === index) {
      setSheetOpen(false);
      const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
      window.scrollTo({ top: 0, behavior: reduced ? "instant" : "smooth" });
      return;
    }
    skipBackCleanupForNavigation();
    setSheetOpen(false);
    // The direct tab is already selected on a profile. Reuse the previous
    // list entry when possible, without navigating back through an open sheet.
    if (singlet && href === "/friends" && pathname.startsWith("/systems/")) {
      router.returnTo(href);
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
      <div className="solara-tab-dock fixed inset-x-0 bottom-0 z-50">
        <nav aria-label={t("nav.mobilePrimary")} className="solara-tabs mx-auto max-w-2xl">
          {selected >= 0 && (
            <span
              aria-hidden="true"
              className="solara-tab-marker"
              style={{ transform: `translateX(${selected * 100}%)` }}
            />
          )}
          {tabs.map(({ href, icon: Icon, label }, index) => {
            const current = getCurrentRoute(pathname, href);
            const announce = href === "/notifications" && unreadDescription;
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
                aria-describedby={announce ? notificationBadgeId : undefined}
                onPointerDown={() => { if (!current) selection(); }}
                className={cn(tabClass, selected === index ? "text-ios-blue" : "text-muted-foreground")}
              >
                <span className="relative" aria-hidden="true">
                  <Icon size={23} strokeWidth={selected === index ? 2.4 : 1.8} />
                  {announce && <UnreadBadge count={unreadCount} />}
                </span>
                <span>{label}</span>
                {announce && <span hidden id={notificationBadgeId}>{unreadDescription}</span>}
              </Link>
            );
          })}

          {!singlet && (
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
                  <UnreadBadge count={unreadCount} />
                )}
              </div>
              <span>{t("nav.more")}</span>
              {unreadDescription && <span hidden id={moreBadgeId}>{unreadDescription}</span>}
            </button>
          )}
        </nav>
      </div>

      {!singlet && (
        <BottomSheet
          open={sheetOpen}
          onClose={() => setSheetOpen(false)}
          title={t("nav.more")}
        >
          <div className="divide-y divide-border">
            {moreItems.map(({ href, icon: Icon, label }) => {
              const current = getCurrentRoute(pathname, href);
              const showBadge = href === "/notifications" && unreadCount > 0;
              return (
                <Link
                  key={href}
                  href={href}
                  prefetch={pathname !== href}
                  aria-current={current}
                  aria-describedby={showBadge ? notificationBadgeId : undefined}
                  onNavigate={(event) => {
                    event.preventDefault();
                    navigate(href, tabs.length);
                  }}
                  className="solara-row flex min-h-14 items-center gap-4 px-1 py-3 ios-press"
                >
                  <div className="relative" aria-hidden="true">
                    <div className="solara-link flex items-center justify-center text-ios-blue">
                      <Icon size={22} strokeWidth={1.8} />
                    </div>
                    {showBadge && (
                      <UnreadBadge count={unreadCount} />
                    )}
                  </div>
                  <span className={cn("text-body [overflow-wrap:anywhere]", current ? "solara-link font-bold" : "font-semibold text-foreground")}>
                    {label}
                  </span>
                  {showBadge && <span hidden id={notificationBadgeId}>{unreadDescription}</span>}
                </Link>
              );
            })}
          </div>
        </BottomSheet>
      )}
    </>
  );
}

function UnreadBadge({ count }: { count: number }) {
  return (
    <span className="absolute -top-1.5 -right-2 solara-unread min-w-4 h-4 rounded-full flex items-center justify-center text-[11px] font-bold px-1">
      {count > 99 ? "99+" : count}
    </span>
  );
}
