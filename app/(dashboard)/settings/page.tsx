"use client";

import { TabPage } from "@/components/layout/TabPage";

import { useSession, signOut } from "next-auth/react";
import { clearPersistentSwrCache } from "@/lib/swr-cache-provider";
import { useState, type ReactNode } from "react";
import { LocalizedLink as Link } from "@/components/navigation/LocalizedLink";
import { useListPosition } from "@/components/navigation/useListPosition";
import {
  User,
  Bell,
  Shield,
  Download,
  Upload,
  Trash2,
  ChevronRight,
  Globe,
  LogOut,
  Palette,
  ListPlus,
  RefreshCw,
  type LucideIcon,
  GitFork,
  ShieldCheck,
} from "lucide-react";
import { LargeTitle } from "@/components/layout/NavBar";
import { Avatar, AvatarFallback } from "@/components/ui/avatar";
import { Button } from "@/components/ui/button";
import { useTheme } from "next-themes";
import { LanguageSelector } from "@/components/language/LanguageSelector";
import { useAccountType, useDashboardSystemId } from "@/components/providers/AccountTypeProvider";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { localizePathname } from "@/lib/i18n";
import { BottomSheet } from "@/components/glass/BottomSheet";

const rowStyle = "flex w-full min-h-[52px] items-center gap-3 py-2 text-left text-body hover:bg-muted/50 active:bg-muted";
const iconStyle = "shrink-0 text-muted-foreground";

function SettingsSection({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mt-6">
      <h2 className="mb-1 border-b border-[var(--separator)] pb-2 text-subheadline font-bold">
        {title}
      </h2>
      {children}
    </section>
  );
}

function SettingsLink({ href, icon: Icon, label, value }: {
  href: string;
  icon: LucideIcon;
  label: string;
  value?: string;
}) {
  return (
    <Link href={href} className={rowStyle}>
      <Icon aria-hidden size={19} className={iconStyle} />
      <span className="min-w-0 flex-1">{label}</span>
      {value && <span className="text-subheadline text-muted-foreground">{value}</span>}
      <ChevronRight aria-hidden size={16} className={iconStyle} />
    </Link>
  );
}

export default function SettingsPage() {
  const { data: session } = useSession();
  const { theme } = useTheme();
  const { t, language } = useLanguage();
  const [signingOut, setSigningOut] = useState(false);
  const [showAccountType, setShowAccountType] = useState(false);
  const [switchingType, setSwitchingType] = useState(false);
  const [typeError, setTypeError] = useState("");

  const currentType = useAccountType();
  const systemId = useDashboardSystemId();
  const profileName = session?.user?.name || t(currentType === "singlet" ? "settings.singlet" : "settings.system");

  async function handleSwitchType() {
    if (!systemId || switchingType) return;
    const targetType = currentType === "system" ? "singlet" : "system";
    setSwitchingType(true);
    setTypeError("");
    try {
      const res = await fetch("/api/account/type", {
        method: "PUT",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json", "X-Solara-System": systemId },
        body: JSON.stringify({
          accountType: targetType,
          acknowledgeDataRisk: currentType === "system",
        }),
      });
      if (!res.ok) {
        setTypeError(t("common.saveError"));
        return;
      }
      setShowAccountType(false);
      clearPersistentSwrCache();
      window.location.reload();
    } catch {
      setTypeError(t("common.saveError"));
    } finally {
      setSwitchingType(false);
    }
  }

  const themeLabel =
    theme === "light" ? t("theme.light") : theme === "dark" ? t("theme.dark") : t("theme.system");

  async function handleSignOut() {
    setSigningOut(true);
    // Wipe this device's persisted SWR cache before leaving so the next user
    // on a shared device never sees the previous account's data.
    clearPersistentSwrCache();
    await signOut({ callbackUrl: localizePathname("/login", language) });
  }

  async function handleExport() {
    const res = await fetch("/api/export", { credentials: "same-origin" });
    const blob = await res.blob();
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "solara-export.json";
    a.click();
    URL.revokeObjectURL(url);
  }

  const { rememberPosition } = useListPosition("settings", true);

  return (
    <TabPage className="solara-tab-page mx-auto w-full max-w-3xl sm:px-4 [overflow-anchor:none]" onClickCapture={rememberPosition}>
      <div className="px-5 pt-14 pb-8">
        <LargeTitle className="px-0">{t("settings.title")}</LargeTitle>
        <Link href="/settings/profile" className={rowStyle}>
          <Avatar aria-hidden className="size-12">
            <AvatarFallback className="bg-secondary text-title-3 font-semibold text-foreground">
              {profileName[0].toUpperCase()}
            </AvatarFallback>
          </Avatar>
          <div className="min-w-0 flex-1">
            <p className="truncate text-headline font-semibold">
              {profileName}
            </p>
            <p className="truncate text-footnote text-muted-foreground">
              {session?.user?.email ?? t("settings.profile")}
            </p>
          </div>
          <ChevronRight aria-hidden size={16} className={iconStyle} />
        </Link>

        {(session?.user as { isAdmin?: boolean } | undefined)?.isAdmin && (
          <SettingsSection title={t("settings.adminSection")}>
            <SettingsLink href="/admin" icon={ShieldCheck} label={t("settings.adminPanel")} />
          </SettingsSection>
        )}

        {currentType === "system" && (
          <SettingsSection title={language === "en" ? "Storage and sync" : language === "es" ? "Almacenamiento y sincronización" : "Armazenamento e sincronização"}>
            <a href="/offline.html" className={rowStyle}>
              <Download className={iconStyle} size={20} />
              <span className="flex-1">{language === "en" ? "Prepare offline copy" : language === "es" ? "Preparar copia sin conexión" : "Preparar cópia offline"}</span>
              <ChevronRight className={iconStyle} size={18} />
            </a>
          </SettingsSection>
        )}
        <SettingsSection title={t("settings.appearance")}>
          <SettingsLink href="/settings/theme" icon={Palette} label={t("settings.themeColors")} value={themeLabel} />
          <div className="flex min-h-[52px] items-center gap-3 text-body">
            <Globe aria-hidden size={19} className={iconStyle} />
            <span className="flex-1">{t("settings.language")}</span>
            <LanguageSelector className="[&>button>svg]:hidden [&>button]:bg-transparent [&>button]:border-0 [&>button]:shadow-none [&>button]:pr-0" />
          </div>
        </SettingsSection>

        {currentType === "system" && (
          <SettingsSection title={t("settings.customization")}>
            <SettingsLink href="/settings/custom-fields" icon={ListPlus} label={t("settings.customFields")} />
            <SettingsLink href="/settings/integrations" icon={GitFork} label={t("settings.integrations")} />
          </SettingsSection>
        )}

        <SettingsSection title={t("settings.account")}>
          <SettingsLink href="/settings/profile" icon={User} label={t("settings.profile")} />
          <SettingsLink href="/settings/notifications" icon={Bell} label={t("settings.notifications")} />
          <SettingsLink href="/settings/privacy" icon={Shield} label={t("settings.privacy")} />
          <button type="button" className={rowStyle} onClick={() => { setTypeError(""); setShowAccountType(true); }}>
            <RefreshCw aria-hidden size={19} className={iconStyle} />
            <span className="flex-1">{t("settings.accountType")}</span>
            <span className="text-subheadline text-muted-foreground">
              {currentType === "singlet" ? t("settings.singlet") : t("settings.system")}
            </span>
            <ChevronRight aria-hidden size={16} className={iconStyle} />
          </button>
        </SettingsSection>

        <SettingsSection title={t("settings.data")}>
          <button type="button" className={rowStyle} onClick={handleExport}>
            <Download aria-hidden size={19} className={iconStyle} />
            {t("settings.exportData")}
          </button>
          {currentType === "system" && <SettingsLink href="/settings/import" icon={Upload} label={t("settings.importData")} />}
        </SettingsSection>

        <div className="mt-6 border-t border-[var(--separator)] pt-2">
          <button type="button" className={rowStyle} onClick={handleSignOut} disabled={signingOut}>
            <LogOut aria-hidden size={19} className={iconStyle} />
            {signingOut ? t("settings.signingOut") : t("settings.signOut")}
          </button>
          <Link href="/settings/delete-account" className={rowStyle + " solara-danger"}>
            <Trash2 aria-hidden size={19} />
            {t("settings.deleteAccount")}
          </Link>
        </div>
      </div>

      <BottomSheet
        open={showAccountType}
        onClose={() => setShowAccountType(false)}
        title={t("settings.accountType")}
      >
        <div className="flex flex-col gap-4">
          <div className="flex items-start gap-3 p-3 rounded-ios-lg bg-ios-blue/5 border border-ios-blue/15">
            <RefreshCw size={20} className="text-ios-blue flex-shrink-0 mt-0.5" />
            <div>
              <p className="text-body font-semibold text-foreground">
                {currentType === "singlet" ? t("settings.system") : t("settings.singlet")}
              </p>
              <p className="text-subheadline text-muted-foreground mt-1">
                {currentType === "singlet"
                  ? t("settings.accountTypeUpgradeDesc")
                  : t("settings.accountTypeSwitchDesc")}
              </p>
            </div>
          </div>

          {typeError && (
            <p role="alert" className="solara-danger text-center text-subheadline">{typeError}</p>
          )}

          <Button
            onClick={handleSwitchType}
            disabled={!systemId || switchingType}
            className="w-full"
          >
            {switchingType ? t("common.saving") : t("common.confirm")}
          </Button>
          <Button
            variant="ghost"
            onClick={() => setShowAccountType(false)}
            className="w-full"
          >
            {t("common.cancel")}
          </Button>
        </div>
      </BottomSheet>
    </TabPage>
  );
}
