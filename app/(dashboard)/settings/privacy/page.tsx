"use client";

import { TabPage } from "@/components/layout/TabPage";
import { BackLink } from "@/components/navigation/BackLink";
import { Shield, Eye, UserCheck } from "lucide-react";
import { GlassCard, GroupedSection, GroupedRow } from "@/components/glass/GlassCard";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { useState } from "react";
import { previewCopy } from "@/lib/preview-copy";
import { setHidePreviews, useHidePreviews } from "@/lib/use-hide-previews";

export default function PrivacySettingsPage() {
  const { language, t } = useLanguage();
  const hidden = useHidePreviews();
  const [saveFailed, setSaveFailed] = useState(false);
  const copy = previewCopy[language];

  return (
    <TabPage className="pb-8">
      <div className="sticky top-0 z-40 glass border-b border-border/40 pt-[var(--safe-top)]">
        <div className="flex items-center px-4 h-11">
          <BackLink href="/settings" />
          <h1 className="text-headline font-semibold absolute left-1/2 -translate-x-1/2">
            {t("settings.privacy")}
          </h1>
        </div>
      </div>

      <div className="px-4 pt-4 flex flex-col gap-4">
        <GlassCard padding="lg">
          <div className="flex items-start gap-3">
            <Shield size={24} className="text-ios-blue flex-shrink-0 mt-1" />
            <div>
              <h2 className="text-headline font-semibold text-foreground mb-1">
                {t("privacy.dataPrivate")}
              </h2>
              <p className="text-subheadline text-muted-foreground">
                {t("privacy.dataPrivateDesc")}
              </p>
            </div>
          </div>
        </GlassCard>

        <GroupedSection>
          <div className="px-4 py-3">
            <label className="flex min-h-12 cursor-pointer items-center justify-between gap-4 text-body font-semibold text-foreground">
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
            {saveFailed && <p role="alert" className="mt-2 text-subheadline text-ios-red">{copy.error}</p>}
          </div>
        </GroupedSection>

        <div>
          <p className="text-footnote font-semibold text-muted-foreground uppercase tracking-wide mb-2 px-1">
            {t("privacy.controls")}
          </p>
          <GroupedSection>
            <GroupedRow
              label={t("privacy.memberVisibility")}
              icon={<Eye size={18} />}
              value={t("privacy.perFriend")}
              chevron
              className="cursor-pointer"
            />
            <GroupedRow
              label={t("privacy.whoCanAdd")}
              icon={<UserCheck size={18} />}
              value={t("privacy.byEmail")}
              chevron
              className="cursor-pointer"
            />
          </GroupedSection>
          <p className="text-caption-1 text-muted-foreground mt-2 px-1">
            {t("privacy.sharingHint")}
          </p>
        </div>
      </div>
    </TabPage>
  );
}
