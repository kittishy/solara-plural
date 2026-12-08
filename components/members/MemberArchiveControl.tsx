"use client";

import { useState } from "react";
import { useRouter } from "next/navigation";
import { useSWRConfig } from "swr";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { useToast } from "@/components/providers/ToastProvider";
import { Button } from "@/components/ui/button";
import { archiveCopy, archiveListKey } from "@/lib/members/archive";
import { swrKeys } from "@/lib/swr";

export function MemberArchiveControl({ id, archived, fronting }: { id: string; archived: boolean; fronting: boolean }) {
  const { language } = useLanguage();
  const copy = archiveCopy[language];
  const router = useRouter();
  const { mutate } = useSWRConfig();
  const { showToast } = useToast();
  const [current, setCurrent] = useState(archived);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const blocked = !current && fronting;

  async function toggle() {
    if (saving || blocked) return;
    setSaving(true);
    setError("");
    try {
      const response = await fetch(`/api/members/${id}`, {
        method: "PATCH", headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ isArchived: !current }),
      });
      if (response.status === 409) {
        setError(copy.front);
        router.refresh();
        return;
      }
      if (!response.ok) throw new Error("archive");
      setCurrent(!current);
      showToast(current ? copy.restored : copy.saved, "success");
      for (const key of [swrKeys.members, archiveListKey, swrKeys.frontHistory]) {
        void mutate(key, undefined, { revalidate: true });
      }
      router.refresh();
    } catch {
      setError(copy.failed);
    } finally {
      setSaving(false);
    }
  }
  return (
    <div className="mx-4 mb-6 space-y-2">
      <p className="text-sm text-muted-foreground">{blocked ? copy.front : current ? copy.restoreHelp : copy.help}</p>
      <Button type="button" variant="outline" disabled={saving || blocked} onClick={toggle} className="min-h-12">
        {current ? copy.restore : copy.archive}
      </Button>
      {error && <p role="alert" className="text-sm text-destructive">{error}</p>}
    </div>
  );
}
