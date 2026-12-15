"use client";

import { TabPage } from "@/components/layout/TabPage";
import { BackLink } from "@/components/navigation/BackLink";
import { useEffect, useState } from "react";
import { useLocalizedRouter } from "@/components/navigation/useLocalizedRouter";
import { Trash2, Save, Lock, Unlock } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { GlassCard } from "@/components/glass/GlassCard";
import { ConfirmDialog } from "@/components/ui/ConfirmDialog";
import { ErrorState } from "@/components/ui/ErrorState";
import { apiFetcher, revalidateNotes } from "@/lib/swr";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { cn } from "@/lib/utils";
import { mutate } from "swr";
import { pinCopy } from "./pin-copy";

interface NoteEditorProps {
  noteId?: string;
}

type EditableNote = {
  title: string | null;
  content: string;
  category: string | null;
  memberId?: string | null;
  isPrivate?: number | boolean;
  isPinned?: boolean;
};

export function NoteEditor({ noteId }: NoteEditorProps) {
  const router = useLocalizedRouter();
  const { t, language } = useLanguage();
  const isNew = !noteId;
  const [loaded, setLoaded] = useState(isNew);
  const [loadFailed, setLoadFailed] = useState(false);
  const [loadAttempt, setLoadAttempt] = useState(0);
  const [saving, setSaving] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [error, setError] = useState("");

  const [title, setTitle] = useState("");
  const [content, setContent] = useState("");
  const [category, setCategory] = useState("");
  const [memberId, setMemberId] = useState<string | null>(null);
  const [isPrivate, setIsPrivate] = useState(true);
  const [wasPinned, setWasPinned] = useState(false);
  const [isPinned, setIsPinned] = useState(false);

  useEffect(() => {
    if (!noteId) return;
    let cancelled = false;
    async function load() {
      try {
        const note = await apiFetcher<EditableNote>(`/api/notes/${noteId}`);
        if (cancelled) return;
        setTitle(note.title ?? "");
        setContent(note.content);
        setCategory(note.category ?? "");
        setMemberId(note.memberId ?? null);
        setIsPrivate(note.isPrivate === 1 || note.isPrivate === true);
        setWasPinned(note.isPinned === true);
        setIsPinned(note.isPinned === true);
      } catch {
        if (!cancelled) setLoadFailed(true);
      } finally {
        if (!cancelled) setLoaded(true);
      }
    }
    void load();
    return () => {
      cancelled = true;
    };
  }, [noteId, loadAttempt]);

  async function handleSave(e: React.FormEvent) {
    e.preventDefault();
    if (saving || deleting || loadFailed) return;
    if (!content.trim()) {
      setError(t("notes.emptyContent"));
      return;
    }
    setError("");
    setSaving(true);
    try {
      const body = {
        title: title.trim() || null,
        content: content.trim(),
        category: category.trim() || null,
        memberId,
        isPrivate,
        ...(wasPinned !== isPinned ? { isPinned } : {}),
      };
      const res = await fetch(
        isNew ? "/api/notes" : `/api/notes/${noteId}`,
        {
          method: isNew ? "POST" : "PUT",
          credentials: "same-origin",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(body),
        }
      );
      const json = await res.json().catch(() => null);
      if (!res.ok || json?.success !== true) {
        setError(typeof json?.error === "string" ? json.error : t("common.saveError"));
        return;
      }
      revalidateNotes();
      void mutate("/api/notes/pinned");
      router.returnTo("/notes");
    } catch {
      setError(t("common.saveError"));
    } finally {
      setSaving(false);
    }
  }

  async function handleDelete() {
    if (!noteId || deleting || saving || loadFailed) return;
    setError("");
    setDeleting(true);
    try {
      const res = await fetch(`/api/notes/${noteId}`, {
        method: "DELETE",
        credentials: "same-origin",
      });
      if (!res.ok) throw new Error("Note deletion failed");
      revalidateNotes();
      void mutate("/api/notes/pinned");
      router.returnTo("/notes");
    } catch {
      setConfirmDelete(false);
      setError(t("common.error"));
    } finally {
      setDeleting(false);
    }
  }

  if (!loaded) {
    return (
      <TabPage busy className="px-4 pt-14">
        <div className="h-8 w-40 rounded bg-muted animate-pulse mb-4" />
        <div className="h-72 rounded-ios-lg bg-muted animate-pulse" />
      </TabPage>
    );
  }

  if (loadFailed) {
    return (
      <TabPage className="px-4 pt-14">
        <Button asChild variant="ghost">
          <BackLink href="/notes" />
        </Button>
        <ErrorState onRetry={() => {
          setLoaded(false);
          setLoadFailed(false);
          setLoadAttempt((attempt) => attempt + 1);
        }} />
      </TabPage>
    );
  }

  return (
    <TabPage className="pb-8">
      <div className="sticky top-0 z-40 glass border-b border-border/40 pt-[var(--safe-top)]">
        <div className="flex items-center justify-between px-4 h-11">
          <BackLink href="/notes" />
          <h1 className="text-headline font-semibold text-foreground absolute left-1/2 -translate-x-1/2">
            {isNew ? t("notes.new") : t("common.edit")}
          </h1>
          <button
            type="button"
            onClick={handleSave}
            disabled={saving || deleting || !content.trim()}
            className="text-body font-semibold text-ios-blue ios-press disabled:opacity-40"
          >
            {saving ? t("common.saving") : t("common.save")}
          </button>
        </div>
      </div>

      <form onSubmit={handleSave} className="flex flex-col gap-4 px-4 pt-4">
        {error && <p role="alert" className="text-subheadline text-ios-red text-center">{error}</p>}
        <GlassCard padding="lg" className="flex flex-col gap-4">
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="title">{t("notes.titleLabel")}</Label>
            <Input
              id="title"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              placeholder={t("notes.untitled")}
              maxLength={200}
            />
          </div>

          <div className="flex flex-col gap-1.5">
            <Label htmlFor="category">{t("notes.category")}</Label>
            <Input
              id="category"
              value={category}
              onChange={(e) => setCategory(e.target.value)}
              placeholder={t("notes.categoryPlaceholder")}
              maxLength={80}
            />
          </div>

          <button
            type="button"
            onClick={() => setIsPrivate(!isPrivate)}
            aria-pressed={isPrivate}
            className={cn(
              "flex items-center gap-3 p-3 rounded-ios-sm ios-press ios-transition",
              isPrivate ? "bg-ios-blue/10" : "bg-secondary"
            )}
          >
            {isPrivate ? (
              <Lock size={18} className="text-ios-blue" />
            ) : (
              <Unlock size={18} className="text-muted-foreground" />
            )}
            <div className="flex-1 text-left">
              <p className="text-body font-semibold text-foreground">
                {isPrivate ? t("notes.private") : t("notes.public")}
              </p>
              <p className="text-caption-1 text-muted-foreground">
                {isPrivate ? t("notes.onlyYouSee") : t("notes.othersSee")}
              </p>
            </div>
          </button>

          <label className="flex min-h-12 cursor-pointer items-center gap-3 rounded-ios-sm bg-secondary p-3">
            <input type="checkbox" checked={isPinned} onChange={(event) => setIsPinned(event.target.checked)}
              className="h-5 w-5 shrink-0 accent-ios-blue" />
            <span>
              <span className="block text-body font-semibold">{pinCopy[language].label}</span>
              <span className="block text-caption-1 text-muted-foreground">{pinCopy[language].hint}</span>
            </span>
          </label>

          <div className="flex flex-col gap-1.5">
            <Label htmlFor="content">{t("notes.content")} *</Label>
            <textarea
              id="content"
              value={content}
              onChange={(e) => setContent(e.target.value)}
              rows={12}
              required
              maxLength={20000}
              className="min-h-[240px] px-4 py-3 rounded-ios-sm bg-[var(--ios-bg-secondary)] text-body resize-y focus:outline-none focus:ring-2 focus:ring-ios-blue font-mono text-[15px]"
            />
          </div>
        </GlassCard>

        {!isNew && (
          <Button
            type="button"
            variant="outline"
            className="w-full text-ios-red border-ios-red/30 hover:bg-ios-red/5"
            onClick={() => setConfirmDelete(true)}
            disabled={saving || deleting}
          >
            <Trash2 size={16} />
            {t("notes.delete")}
          </Button>
        )}

        <Button
          type="submit"
          className="w-full"
          disabled={saving || deleting || !content.trim()}
        >
          <Save size={16} />
          {saving ? t("common.saving") : isNew ? t("notes.save") : t("common.save")}
        </Button>
      </form>

      <ConfirmDialog
        open={confirmDelete}
        onClose={() => { if (!deleting) setConfirmDelete(false); }}
        onConfirm={handleDelete}
        title={t("notes.confirmDeleteTitle")}
        loading={deleting}
      />
    </TabPage>
  );
}
