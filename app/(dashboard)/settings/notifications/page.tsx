"use client";

import { TabPage } from "@/components/layout/TabPage";
import { BackLink } from "@/components/navigation/BackLink";
import useSWR from "swr";
import { apiFetcher } from "@/lib/swr";
import { useEffect, useState } from "react";
import { Bell, BellRing, BellOff } from "lucide-react";
import { GlassCard, GroupedSection, GroupedRow } from "@/components/glass/GlassCard";
import { Button } from "@/components/ui/button";
import { PermissionPrimer } from "@/components/onboarding/PermissionPrimer";
import { requestAndSavePushToken, getPushEnabledState } from "@/lib/notifications/browser";
import {
  getNativePushState,
  isCapacitorNative,
  registerNativePush,
} from "@/lib/notifications/native-push";
import { useHaptics } from "@/lib/haptics";
import type { TranslationKey } from "@/lib/i18n";
import { useLanguage } from "@/components/providers/LanguageProvider";

const errorKeyMap: Record<string, TranslationKey> = {
  notifications_unsupported: "notifications.errors.unsupported",
  push_unsupported: "notifications.errors.pushUnsupported",
  permission_not_granted: "notifications.errors.denied",
  permission_denied: "notifications.errors.denied",
  native_push_unavailable: "notifications.errors.unsupported",
  web_push_not_configured: "notifications.errors.notConfigured",
  subscription_save_failed: "notifications.errors.saveFailed",
  token_save_failed: "notifications.errors.saveFailed",
};

const privacyPath = "/api/notifications/privacy";

function PushPrivacy() {
  const { t } = useLanguage();
  const { data, error, mutate } = useSWR<{ neutral: boolean }>(privacyPath, apiFetcher);
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState(false);

  async function toggle() {
    if (saving || !data || error) return;
    setSaving(true);
    setFailed(false);
    try {
      const neutral = !data.neutral;
      const response = await fetch(privacyPath, {
        method: "PUT",
        cache: "no-store",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ neutral }),
      });
      const result = await response.json();
      if (!response.ok || result?.data?.neutral !== neutral) throw new Error();
      await mutate({ neutral }, { revalidate: false });
    } catch {
      setFailed(true);
    } finally {
      setSaving(false);
    }
  }

  return (
    <GlassCard>
      <div className="p-4">
        <label className="flex min-h-12 cursor-pointer items-center justify-between gap-4">
          <span className="text-headline font-semibold">{t("notifications.neutralPush")}</span>
          {data && !error && <input
            type="checkbox"
            role="switch"
            className="h-6 w-6 shrink-0 accent-ios-blue"
            aria-describedby="neutral-push-hint"
            checked={data.neutral}
            disabled={saving}
            onChange={toggle}
          />}
        </label>
        <p id="neutral-push-hint" className="text-subheadline text-muted-foreground">{t("notifications.neutralPushHint")}</p>
        {(error || failed) && <p role="alert" className="mt-2 text-subheadline text-ios-red">{t("notifications.neutralPushError")}</p>}
        {error && <Button variant="secondary" onClick={() => void mutate()}>{t("notifications.neutralPushRetry")}</Button>}
      </div>
    </GlassCard>
  );
}

export default function NotificationsSettingsPage() {
  const { t } = useLanguage();
  const { success, error: errorHaptic } = useHaptics();
  const [permission, setPermission] = useState<
    NotificationPermission | "unsupported" | "needs-sync" | null
  >(null);
  const [enabling, setEnabling] = useState(false);
  const [error, setError] = useState("");
  const [primerOpen, setPrimerOpen] = useState(false);
  const [testing, setTesting] = useState(false);
  const [testMsg, setTestMsg] = useState<{ ok: boolean; text: string } | null>(null);
  const [nativeMode, setNativeMode] = useState(false);

  useEffect(() => {
    if (typeof window === "undefined") return;

    let cancelled = false;
    // Re-read the real state on mount AND every time the screen regains focus.
    // An existing push subscription is the source of truth: Samsung Internet in
    // a standalone PWA can report permission "default" even after granting,
    // which used to make this screen flip back to "Enable" and re-prompt.
    const refresh = async () => {
      if (isCapacitorNative()) {
        setNativeMode(true);
        const nativeState = await getNativePushState();
        if (cancelled) return;
        if (nativeState === "enabled") setPermission("granted");
        else if (nativeState === "granted-no-token") {
          const result = await registerNativePush({ prompt: false });
          if (!cancelled) setPermission(result.success ? "granted" : "needs-sync");
        } else if (nativeState === "unavailable") setPermission("unsupported");
        else if (nativeState === "denied") setPermission("denied");
        else setPermission("default");
        return;
      }

      setNativeMode(false);
      const state = await getPushEnabledState();
      if (cancelled) return;
      if (state === "enabled") setPermission("granted");
      else if (state === "unsupported") setPermission("unsupported");
      else if (state === "denied") setPermission("denied");
      else if (state === "granted-no-sub") setPermission("needs-sync");
      else setPermission("default");
    };
    void refresh();

    const onVisibility = () => {
      if (document.visibilityState === "visible") void refresh();
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      cancelled = true;
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, []);

  async function enable() {
    setEnabling(true);
    setError("");
    try {
      const result = nativeMode ? await registerNativePush() : await requestAndSavePushToken();
      if (!result.success) {
        setError(t(errorKeyMap[result.reason] ?? "notifications.errors.unknown"));
        errorHaptic();
      } else {
        setPermission("granted");
        success();
      }
    } catch {
      setError(t("notifications.errors.unknown"));
      errorHaptic();
    } finally {
      setEnabling(false);
    }
  }

  async function sendTest() {
    setTesting(true);
    setTestMsg(null);

    try {
      const device = nativeMode
        ? await registerNativePush({ prompt: false })
        : await requestAndSavePushToken({ prompt: false });
      if (!device.success) {
        setTestMsg({
          ok: false,
          text: t(errorKeyMap[device.reason] ?? "notifications.errors.unknown"),
        });
        errorHaptic();
        return;
      }

      const res = await fetch("/api/notifications/test", {
        method: "POST",
        credentials: "same-origin",
        cache: "no-store",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ deviceId: device.id }),
      });
      const json = await res.json().catch(() => null);
      if (res.ok && json?.success) {
        setTestMsg({ ok: true, text: t("notifications.testSent") });
        success();
      } else if (json?.error === "no_active_subscriptions") {
        setTestMsg({ ok: false, text: t("notifications.testNoSubs") });
        errorHaptic();
      } else {
        setTestMsg({ ok: false, text: t(res.status === 429 ? "notifications.testRateLimited" : "notifications.testFailed") });
        errorHaptic();
      }
    } catch {
      setTestMsg({ ok: false, text: t("notifications.testFailed") });
      errorHaptic();
    } finally {
      setTesting(false);
    }
  }

  // Already-granted users (resync) skip the explainer; new users see the
  // pre-permission primer first so the OS popup never appears cold.
  function handleEnableClick() {
    if (permission === "granted" || permission === "needs-sync") {
      void enable();
    } else {
      setPrimerOpen(true);
    }
  }

  const statusTitle =
    permission === "granted"
      ? t("notifications.pushEnabled")
      : permission === "denied"
        ? t("notifications.pushBlocked")
        : permission === "needs-sync"
          ? t("notifications.needsSync")
          : permission === "unsupported"
          ? t("notifications.pushUnsupported")
          : t("notifications.pushDisabled");

  const statusDesc =
    permission === "granted"
      ? t("notifications.pushEnabledDesc")
      : permission === "denied"
        ? t("notifications.pushBlockedDesc")
        : permission === "needs-sync"
          ? t("notifications.needsSyncDesc")
          : permission === "unsupported"
          ? t("notifications.pushUnsupportedDesc")
          : t("notifications.pushDisabledDesc");

  return (
    <TabPage className="pb-8">
      <div className="sticky top-0 z-40 glass border-b border-border/40 pt-[var(--safe-top)]">
        <div className="flex items-center px-4 h-11">
          <BackLink href="/settings" />
          <h1 className="text-headline font-semibold absolute left-1/2 -translate-x-1/2">
            {t("notifications.title")}
          </h1>
        </div>
      </div>

      <div className="px-4 pt-4 flex flex-col gap-4">
        <GlassCard padding="lg">
          <div className="flex flex-col items-center gap-3 text-center">
            {permission === "granted" ? (
              <BellRing size={32} className="text-ios-green" />
            ) : permission === "denied" ? (
              <BellOff size={32} className="text-ios-red" />
            ) : (
              <Bell size={32} className="text-muted-foreground" />
            )}
            <div>
              {permission === null ? (
                <p className="text-subheadline text-muted-foreground">{t("common.loading")}</p>
              ) : (
                <>
                  <h2 className="text-title-3 text-foreground">{statusTitle}</h2>
                  <p className="text-subheadline text-muted-foreground mt-1">{statusDesc}</p>
                </>
              )}
            </div>
            {(permission === "default" || permission === "needs-sync" || permission === "granted") && (
              <Button onClick={handleEnableClick} disabled={enabling || testing}>
                {enabling
                  ? t("notifications.enabling")
                  : permission !== "default"
                    ? t("notifications.resync")
                    : t("notifications.enablePush")}
              </Button>
            )}
            {permission === "denied" && (
              <p className="text-subheadline text-muted-foreground">
                {t(nativeMode ? "notifications.deniedNativeHowTo" : "notifications.deniedHowTo")}
              </p>
            )}
            {error && (
              <p role="alert" className="text-subheadline text-ios-red">{error}</p>
            )}
            {permission === "granted" && (
              <>
                <Button
                  variant="secondary"
                  onClick={sendTest}
                  disabled={testing || enabling}
                >
                  {testing
                    ? t("notifications.sendingTest")
                    : t("notifications.sendTest")}
                </Button>
                {testMsg && (
                  <p role="status"
                    className={`text-subheadline ${
                      testMsg.ok ? "text-ios-green" : "text-ios-red"
                    }`}
                  >
                    {testMsg.text}
                  </p>
                )}
              </>
            )}
          </div>
        </GlassCard>

        <PushPrivacy />

        <div>
          <p className="text-footnote font-semibold text-muted-foreground uppercase tracking-wide mb-2 px-1">
            {t("notifications.types")}
          </p>
          <GroupedSection>
            <GroupedRow label={t("notifications.frontChanges")} value={t("notifications.active")} />
            <GroupedRow label={t("notifications.friendRequests")} value={t("notifications.active")} />
          </GroupedSection>
          <p className="text-caption-1 text-muted-foreground mt-2 px-1">
            {t("notifications.allSentWhenActive")}
          </p>
        </div>
      </div>

      <PermissionPrimer
        open={primerOpen}
        onClose={() => setPrimerOpen(false)}
        onAllow={enable}
        icon={BellRing}
        title={t("notifications.primer.title")}
        description={t("notifications.primer.body")}
        benefits={[
          t("notifications.primer.b1"),
          t("notifications.primer.b2"),
        ]}
        allowLabel={t("notifications.primer.allow")}
        laterLabel={t("notifications.primer.later")}
        tint="var(--ios-green)"
      />
    </TabPage>
  );
}
