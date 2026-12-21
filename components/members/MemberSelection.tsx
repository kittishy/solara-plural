"use client";

import { useState } from "react";
import { Trash2 } from "lucide-react";
import { BottomSheet } from "@/components/glass/BottomSheet";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { useToast } from "@/components/providers/ToastProvider";
import { selectionCopy } from "./selection-copy";
import { sameSelection, type ReviewedMember } from "./selection";

type Props = {
  systemId: string;
  selected: ReviewedMember[];
  visibleCount: number;
  onSelectVisible: () => void;
  onCancel: () => void;
  onRefresh: (deletedIds: Set<string>) => void;
};

export function MemberSelection({
  systemId, selected, visibleCount, onSelectVisible, onCancel, onRefresh,
}: Props) {
  const { language, t } = useLanguage();
  const copy = selectionCopy[language];
  const { showToast } = useToast();
  const [review, setReview] = useState<ReviewedMember[] | null>(null);
  const [deleting, setDeleting] = useState(false);
  const unchanged = review && sameSelection(review, selected);

  async function confirm() {
    if (deleting || !review || !unchanged) return;
    setDeleting(true);
    let conflict = false;
    let removed = false;
    try {
      const response = await fetch("/api/members", {
        method: "DELETE",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json", "X-Solara-System": systemId },
        body: JSON.stringify({ members: review }),
      });
      if (response.status === 401 || response.status === 403) {
        // Re-enter through the protected layout before loading another account's list.
        window.location.reload();
        return;
      }
      conflict = response.status === 409;
      const result = await response.json();
      removed = response.ok && result?.success === true && result?.data?.deleted === review.length;
    } catch {
      // A lost response is ambiguous. Refresh before offering another deletion.
    }
    setDeleting(false);
    setReview(null);
    showToast(removed ? copy.done(review.length) : conflict ? copy.conflict : copy.error,
      removed ? "success" : "error");
    onRefresh(new Set(removed ? review.map(row => row.id) : []));
  }

  return (
    <div className="absolute inset-x-0 bottom-0 border-b border-border bg-background px-4 py-1">
      <div className="flex flex-wrap items-center justify-between gap-x-3 text-subheadline">
        <span role="status" className="font-semibold">{copy.count(selected.length)}</span>
        <button type="button" className="min-h-11 font-semibold" onClick={onCancel} disabled={deleting}>
          {t("common.cancel")}
        </button>
      </div>
      <p className="sr-only sm:not-sr-only text-footnote text-muted-foreground">{copy.hint}</p>
      <div className="flex flex-wrap items-center justify-between gap-x-3 text-subheadline font-semibold">
        <button type="button" disabled={deleting || !visibleCount} onClick={onSelectVisible}
          className="min-h-11 solara-link disabled:opacity-50">
          {visibleCount && selected.length === visibleCount ? copy.clear : copy.visible}
        </button>
        <button type="button" className="solara-danger inline-flex min-h-11 items-center gap-2 disabled:opacity-50"
          disabled={deleting || !selected.length}
          onClick={() => setReview(selected.map(({ id, name }) => ({ id, name })))}>
          <Trash2 aria-hidden size={18} />
          {t("common.delete")}
        </button>
      </div>
      <BottomSheet open={!!review} title={copy.review(review?.length ?? 0)}
        onClose={() => { if (!deleting) setReview(null); }}>
        {review && (
          <div className="grid gap-4">
            <p>{copy.warning}</p>
            <ul className="max-h-[34dvh] overflow-y-auto divide-y divide-border" tabIndex={0}>
              {review.map(row => (
                <li key={row.id} className="py-2 font-semibold [overflow-wrap:anywhere]"><bdi>{row.name}</bdi></li>
              ))}
            </ul>
            {!unchanged && <p role="alert">{copy.conflict}</p>}
            <div className="flex flex-wrap items-center justify-between gap-2 font-semibold">
              <button type="button" className="min-h-12 px-2" disabled={deleting} onClick={() => setReview(null)}>
                {t("common.cancel")}
              </button>
              <button type="button" className="solara-danger inline-flex min-h-12 items-center gap-2 px-2 disabled:opacity-50"
                disabled={deleting || !unchanged} onClick={confirm}>
                <Trash2 aria-hidden size={18} />
                {deleting ? t("common.deleting") : t("common.delete")}
              </button>
            </div>
          </div>
        )}
      </BottomSheet>
    </div>
  );
}
