"use client";

import { useEffect, useState } from "react";
import { useLocalizedRouter } from "@/components/navigation/useLocalizedRouter";
import { LocalizedLink } from "@/components/navigation/LocalizedLink";
import { ArrowLeft, Trash2, Save } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { GlassCard } from "@/components/glass/GlassCard";
import { AvatarUpload } from "@/components/members/AvatarUpload";
import { MemberColorPicker } from "@/components/members/MemberColorPicker";
import {
  CustomFieldInputs,
  type MemberCustomField,
} from "@/components/members/CustomFieldInputs";
import { ConfirmDialog } from "@/components/ui/ConfirmDialog";
import { ErrorState } from "@/components/ui/ErrorState";
import { apiFetcher, revalidateMembersAndFront } from "@/lib/swr";
import { useLanguage } from "@/components/providers/LanguageProvider";

interface MemberEditorProps {
  memberId?: string;
}

type Member = {
  id: string;
  name: string;
  pronouns: string | null;
  avatarUrl: string | null;
  description: string | null;
  color: string | null;
  role: string | null;
  tags: string[];
  notes: string | null;
  customFieldValues?: Record<string, string>;
};

const DEFAULT_COLOR = "#8B5CF6";

export function MemberEditor({ memberId }: MemberEditorProps) {
  const router = useLocalizedRouter();
  const { t } = useLanguage();
  const isNew = !memberId;

  const [loaded, setLoaded] = useState(isNew);
  const [loadFailed, setLoadFailed] = useState(false);
  const [loadAttempt, setLoadAttempt] = useState(0);
  const [saving, setSaving] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [error, setError] = useState("");

  const [name, setName] = useState("");
  const [pronouns, setPronouns] = useState("");
  const [description, setDescription] = useState("");
  const [role, setRole] = useState("");
  const [color, setColor] = useState(DEFAULT_COLOR);
  const [tags, setTags] = useState<string[]>([]);
  const [tagInput, setTagInput] = useState("");
  const [avatarUrl, setAvatarUrl] = useState<string | null>(null);

  const [customFields, setCustomFields] = useState<MemberCustomField[]>([]);
  const [customValues, setCustomValues] = useState<Record<string, string>>({});

  useEffect(() => {
    let cancelled = false;
    async function load() {
      try {
        if (memberId) {
          const member = await apiFetcher<Member>(`/api/members/${memberId}`);
          if (cancelled) return;
          setName(member.name);
          setPronouns(member.pronouns ?? "");
          setDescription(member.description ?? "");
          setRole(member.role ?? "");
          setColor(member.color ?? DEFAULT_COLOR);
          setTags(member.tags ?? []);
          setAvatarUrl(member.avatarUrl ?? null);
          setCustomValues(member.customFieldValues ?? {});
        }

        const schema = await apiFetcher<{ fields: MemberCustomField[] }>("/api/custom-fields").catch(() => null);
        if (schema && !cancelled) setCustomFields(schema.fields ?? []);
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
  }, [memberId, loadAttempt]);

  function addTag() {
    const trimmed = tagInput.trim();
    if (!trimmed || tags.includes(trimmed)) return;
    setTags([...tags, trimmed]);
    setTagInput("");
  }

  function removeTag(tag: string) {
    setTags(tags.filter((t) => t !== tag));
  }

  async function handleSave(e: React.FormEvent) {
    e.preventDefault();
    if (saving || deleting || loadFailed) return;
    setError("");
    if (!name.trim()) {
      setError(t("members.nameRequired"));
      return;
    }
    setSaving(true);
    try {
      const body = {
        name: name.trim(),
        pronouns: pronouns.trim() || null,
        description: description.trim() || null,
        role: role.trim() || null,
        color,
        tags,
        avatarUrl: avatarUrl || null,
        customFieldValues: customValues,
      };
      const res = await fetch(
        isNew ? "/api/members" : `/api/members/${memberId}`,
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
      revalidateMembersAndFront();
      router.push(isNew ? "/members" : `/members/${memberId}`);
      router.refresh();
    } catch {
      setError(t("common.saveError"));
    } finally {
      setSaving(false);
    }
  }

  async function handleDelete() {
    if (!memberId || deleting || saving || loadFailed) return;
    setError("");
    setDeleting(true);
    try {
      const res = await fetch(`/api/members/${memberId}`, {
        method: "DELETE",
        credentials: "same-origin",
      });
      const json = await res.json().catch(() => null);
      if (!res.ok || json?.success !== true) {
        setConfirmDelete(false);
        setError(typeof json?.error === "string" ? json.error : t("common.error"));
        return;
      }
      revalidateMembersAndFront();
      router.push("/members");
      router.refresh();
    } catch {
      setConfirmDelete(false);
      setError(t("common.error"));
    } finally {
      setDeleting(false);
    }
  }

  if (!loaded) {
    return (
      <div className="px-4 pt-14 pb-6">
        <div className="h-8 w-40 rounded bg-muted animate-pulse mb-4" />
        <div className="h-72 rounded-ios-lg bg-muted animate-pulse" />
      </div>
    );
  }

  if (loadFailed) {
    return (
      <div className="px-4 pt-14">
        <Button asChild variant="ghost">
          <LocalizedLink href="/members"><ArrowLeft size={18} />{t("common.back")}</LocalizedLink>
        </Button>
        <ErrorState onRetry={() => {
          setLoaded(false);
          setLoadFailed(false);
          setLoadAttempt((attempt) => attempt + 1);
        }} />
      </div>
    );
  }

  return (
    <div className="animate-fade-in pb-[max(var(--safe-bottom),24px)]">
      <div className="sticky top-0 z-40 glass border-b border-border/40 pt-[var(--safe-top)]">
        <div className="flex items-center justify-between px-3 sm:px-4 h-10 sm:h-11">
          <button
            type="button"
            onClick={() => router.back()}
            className="flex items-center gap-1 text-ios-blue ios-press -ml-1"
          >
            <ArrowLeft size={18} strokeWidth={2.5} />
            <span className="text-body">{t("common.back")}</span>
          </button>
          <h1 className="text-headline font-semibold text-foreground absolute left-1/2 -translate-x-1/2">
            {isNew ? t("members.new") : t("common.edit")}
          </h1>
          <button
            type="button"
            onClick={handleSave}
            disabled={saving || deleting || !name.trim()}
            className="text-body font-semibold text-ios-blue ios-press disabled:opacity-40"
          >
            {saving ? t("common.saving") : t("common.save")}
          </button>
        </div>
      </div>

      <form onSubmit={handleSave} className="flex flex-col gap-3 sm:gap-4 px-3 sm:px-4 pt-3 sm:pt-4">
        {error && <p role="alert" className="text-subheadline text-ios-red text-center">{error}</p>}
        <GlassCard padding="none" className="flex flex-col gap-4 p-4 sm:p-6 sm:gap-5">
          <AvatarUpload
            currentUrl={avatarUrl}
            memberColor={color}
            memberName={name || "?"}
            onUpload={(url) => setAvatarUrl(url || null)}
          />

          <div>
            <p className="text-caption-1 sm:text-footnote font-semibold text-muted-foreground uppercase tracking-wide mb-2">
              {t("members.color")}
            </p>
            <MemberColorPicker value={color} onChange={setColor} />
          </div>
        </GlassCard>

        <GlassCard padding="none" className="flex flex-col gap-3.5 p-4 sm:p-6 sm:gap-4">
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="name">{t("members.name")} *</Label>
            <Input
              id="name"
              value={name}
              onChange={(e) => setName(e.target.value)}
              required
              maxLength={80}
            />
          </div>

          <div className="flex flex-col gap-1.5">
            <Label htmlFor="pronouns">{t("members.pronouns")}</Label>
            <Input
              id="pronouns"
              value={pronouns}
              onChange={(e) => setPronouns(e.target.value)}
              placeholder={t("members.pronounsPlaceholder")}
              maxLength={60}
            />
          </div>

          <div className="flex flex-col gap-1.5">
            <Label htmlFor="role">{t("members.role")}</Label>
            <Input
              id="role"
              value={role}
              onChange={(e) => setRole(e.target.value)}
              placeholder={t("members.rolePlaceholder")}
              maxLength={80}
            />
          </div>

          <div className="flex flex-col gap-1.5">
            <Label htmlFor="description">{t("members.description")}</Label>
            <textarea
              id="description"
              value={description}
              onChange={(e) => setDescription(e.target.value)}
              rows={4}
              maxLength={2000}
              className="min-h-[96px] sm:min-h-[112px] px-3 sm:px-4 py-2.5 sm:py-3 rounded-ios-sm bg-[var(--ios-bg-secondary)] text-body resize-y focus:outline-none focus:ring-2 focus:ring-ios-blue"
            />
          </div>

          <div className="flex flex-col gap-1.5">
            <Label htmlFor="tags">{t("members.tags")}</Label>
            <div className="flex gap-2">
              <Input
                id="tags"
                value={tagInput}
                onChange={(e) => setTagInput(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    addTag();
                  }
                }}
                placeholder={t("members.tagPlaceholder")}
                className="flex-1"
              />
              <Button
                type="button"
                variant="secondary"
                onClick={addTag}
                disabled={!tagInput.trim()}
              >
                {t("members.addTag")}
              </Button>
            </div>
            {tags.length > 0 && (
              <div className="flex flex-wrap gap-1.5 mt-2">
                {tags.map((tag) => (
                  <button
                    key={tag}
                    type="button"
                    onClick={() => removeTag(tag)}
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-secondary text-caption-1 font-semibold ios-press"
                  >
                    {tag}
                    <span className="text-muted-foreground">×</span>
                  </button>
                ))}
              </div>
            )}
          </div>
        </GlassCard>

        {customFields.length > 0 && (
          <GlassCard padding="none" className="p-4 sm:p-6">
            <p className="text-footnote font-semibold text-muted-foreground uppercase tracking-wide mb-3">
              {t("members.customFields")}
            </p>
            <CustomFieldInputs
              fields={customFields}
              values={customValues}
              onChange={(id, v) =>
                setCustomValues((prev) => ({ ...prev, [id]: v }))
              }
            />
          </GlassCard>
        )}

        {!isNew && (
          <Button
            type="button"
            variant="outline"
            className="w-full text-ios-red border-ios-red/30 hover:bg-ios-red/5"
            onClick={() => setConfirmDelete(true)}
            disabled={saving || deleting}
          >
            <Trash2 size={16} />
            {t("members.delete")}
          </Button>
        )}

        <Button
          type="submit"
          className="w-full"
          disabled={saving || deleting || !name.trim()}
        >
          <Save size={16} />
          {saving ? t("common.saving") : isNew ? t("members.createMember") : t("members.saveChanges")}
        </Button>
      </form>

      <ConfirmDialog
        open={confirmDelete}
        onClose={() => { if (!deleting) setConfirmDelete(false); }}
        onConfirm={handleDelete}
        title={t("members.confirmDeleteTitle")}
        description={t("members.confirmDeleteDesc", { name })}
        loading={deleting}
      />
    </div>
  );
}
