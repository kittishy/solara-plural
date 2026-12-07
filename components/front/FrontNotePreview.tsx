"use client";

import { useEffect, useId, useState } from "react";
import { flushSync } from "react-dom";
import { Eye, EyeOff } from "lucide-react";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { previewCopy } from "@/lib/preview-copy";
import { subscribePreviewDismiss, useHidePreviews } from "@/lib/use-hide-previews";

function ConcealedNote({ note }: { note: string }) {
  const { language } = useLanguage();
  const copy = previewCopy[language];
  const [revealed, setRevealed] = useState(false);
  const id = useId();
  useEffect(() => {
    // Commit before the browser freezes or snapshots the page.
    return subscribePreviewDismiss(() => flushSync(() => setRevealed(false)));
  }, []);
  const Icon = revealed ? EyeOff : Eye;
  return (
    <div className="min-w-0">
      <button
        type="button"
        aria-expanded={revealed}
        aria-controls={id}
        className="inline-flex min-h-12 items-center gap-2 text-subheadline font-semibold text-foreground"
        onClick={() => setRevealed((open) => !open)}
      >
        <Icon size={16} aria-hidden />
        {revealed ? copy.conceal : copy.reveal}
      </button>
      <p id={id} hidden={!revealed} className="whitespace-pre-wrap break-words text-subheadline text-foreground">
        {revealed && note}
      </p>
    </div>
  );
}

export function FrontNotePreview({ note }: { note: string }) {
  const hidden = useHidePreviews();
  const { t } = useLanguage();
  if (hidden) return <ConcealedNote key={note} note={note} />;
  return (
    <p className="line-clamp-2 min-w-0 break-words text-subheadline text-muted-foreground">
      <span className="font-semibold text-foreground">{t("front.note")}: </span>
      {note}
    </p>
  );
}
