"use client";

import { TabPage } from "@/components/layout/TabPage";
import { BackLink } from "@/components/navigation/BackLink";
import { ChevronRight } from "lucide-react";
import { LocalizedLink as Link } from "@/components/navigation/LocalizedLink";
import { useAccountType } from "@/components/providers/AccountTypeProvider";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { useState } from "react";
import { previewCopy } from "@/lib/preview-copy";
import { setHidePreviews, useHidePreviews } from "@/lib/use-hide-previews";

export default function PrivacySettingsPage() {
  const { language, t } = useLanguage();
  const singlet = useAccountType() === "singlet";
  const hidden = useHidePreviews();
  const [saveFailed, setSaveFailed] = useState(false);
  const copy = previewCopy[language];

  return (
    <TabPage className="mx-auto w-full max-w-2xl px-5 pb-8 pt-[max(1rem,var(--safe-top))] sm:px-8">
      <header className="mb-6">
        <BackLink href="/settings" className="solara-link" />
        <h1 className="mt-2 text-title-1 font-bold">{t("settings.privacy")}</h1>
      </header>

      <section className="space-y-3 text-body">
        <h2 className="text-headline font-semibold">{t("privacy.dataPrivate")}</h2>
        <p>{t(singlet ? "privacy.singletDesc" : "privacy.dataPrivateDesc")}</p>
        {!singlet && (
          <>
            <p>{t("privacy.fields")}</p>
            <p>{t("privacy.privateFields")}</p>
            <p>{t("privacy.legacy")}</p>
            <p>{t("privacy.sharingHint")}</p>
          </>
        )}
        <Link href="/friends" className="solara-link inline-flex min-h-12 items-center gap-2 font-semibold">
          {t("privacy.manage")}
          <ChevronRight size={18} aria-hidden />
        </Link>
        <p className="text-subheadline text-muted-foreground">{t("privacy.invites")}</p>
      </section>

      {!singlet && (
        <div className="mt-6 border-t border-border pt-4">
          <label className="flex min-h-12 cursor-pointer items-center justify-between gap-4 text-body font-semibold">
            {copy.title}
            <input
              type="checkbox"
              role="switch"
              aria-describedby="preview-preference-hint"
              checked={hidden}
              onChange={(event) => setSaveFailed(!setHidePreviews(event.target.checked))}
              className="h-5 w-5 shrink-0 accent-primary focus-visible:outline-2 focus-visible:outline-offset-4"
            />
          </label>
          <p id="preview-preference-hint" className="text-subheadline text-muted-foreground">
            {copy.description}
          </p>
          {saveFailed && <p role="alert" className="solara-danger mt-2 text-subheadline">{copy.error}</p>}
        </div>
      )}
    </TabPage>
  );
}
