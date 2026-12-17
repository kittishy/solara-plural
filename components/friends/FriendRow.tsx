"use client";

import { ChevronDown, ChevronRight, Shield, UserMinus } from "lucide-react";
import { LocalizedLink } from "@/components/navigation/LocalizedLink";
import { useLanguage } from "@/components/providers/LanguageProvider";
import DynamicAvatarImage from "@/components/ui/DynamicAvatarImage";
import { useShareExpiry } from "@/lib/use-share-expiry";

export type SystemSummary = {
  id: string;
  name: string;
  accountType?: string;
  description?: string | null;
  avatarMode?: string;
  avatarEmoji?: string | null;
  avatarUrl?: string | null;
};
type FrontMember = {
  id: string;
  name: string;
  expiresAt?: string | null;
  avatarUrl?: string | null;
  color?: string | null;
};
export type Friend = SystemSummary & {
  sharedMembers?: FrontMember[];
  currentFront?: { members: FrontMember[] } | null;
};

export function SystemAvatar({ system }: { system: SystemSummary }) {
  return (
    <span
      aria-hidden
      className="grid size-11 shrink-0 place-items-center overflow-hidden rounded-full bg-secondary text-xl"
    >
      {system.avatarMode === "url" && system.avatarUrl ? (
        <DynamicAvatarImage
          src={system.avatarUrl}
          alt=""
          className="size-full object-cover"
        />
      ) : (
        system.avatarEmoji || Array.from(system.name)[0]
      )}
    </span>
  );
}
export function FriendRow({
  friend,
  canShare,
  onRemove,
  onShare,
}: {
  friend: Friend;
  canShare: boolean;
  onRemove: () => void;
  onShare: () => void;
}) {
  const { t } = useLanguage();
  const path = "/systems/" + encodeURIComponent(friend.id);
  const grants =
    friend.accountType === "system" ? (friend.sharedMembers ?? []) : [];
  const isActive = useShareExpiry(grants);
  const members = grants.filter(isActive);
  const frontIds = new Set(friend.currentFront?.members.map((m) => m.id));
  const front = members.filter((m) => frontIds.has(m.id));
  const other = members.filter((m) => !frontIds.has(m.id));
  function profile(m: FrontMember) {
    return (
      <LocalizedLink
        key={m.id}
        prefetch={false}
        href={path + "#member-" + encodeURIComponent(m.id)}
        className="flex min-h-12 min-w-0 items-center gap-2 text-subheadline font-semibold hover:underline"
      >
        {m.avatarUrl ? (
          <DynamicAvatarImage
            src={m.avatarUrl}
            alt=""
            size={28}
            className="size-7 shrink-0 rounded-full object-cover"
          />
        ) : (
          <span
            aria-hidden
            className="grid size-7 shrink-0 place-items-center rounded-full bg-secondary text-footnote"
            style={
              m.color && /^#[\da-f]{6}$/i.test(m.color)
                ? { backgroundColor: m.color + "28" }
                : undefined
            }
          >
            {Array.from(m.name)[0]}
          </span>
        )}
        <span className="truncate">{m.name}</span>
        <ChevronRight
          aria-hidden
          size={16}
          className="shrink-0 text-muted-foreground"
        />
      </LocalizedLink>
    );
  }
  return (
    <article className="border-b border-[var(--separator)] py-3 last:border-0">
      <div className="flex items-center">
        <LocalizedLink
          href={path}
          prefetch={false}
          className="flex min-h-12 min-w-0 flex-1 items-center gap-3"
        >
          <SystemAvatar system={friend} />
          <span className="min-w-0">
            <span className="block truncate text-body font-bold">
              {friend.name}
            </span>
            {friend.description && (
              <span className="block truncate text-footnote text-muted-foreground">
                {friend.description}
              </span>
            )}
          </span>
        </LocalizedLink>
        {canShare && (
          <button
            aria-label={t("sharing.title") + " · " + friend.name}
            className="grid size-12 shrink-0 place-items-center text-ios-blue ios-press"
            onClick={onShare}
          >
            <Shield aria-hidden size={20} />
          </button>
        )}
        <button
          aria-label={t("friends.removeFriend") + " · " + friend.name}
          className="grid size-12 shrink-0 place-items-center text-muted-foreground hover:text-ios-red ios-press"
          onClick={onRemove}
        >
          <UserMinus aria-hidden size={19} />
        </button>
      </div>
      <div className="sm:pl-14">
        {!!front.length && (
          <div className="flex flex-wrap items-center gap-x-4">
            <span className="text-footnote text-muted-foreground">
              {t("sharing.front")}
            </span>
            {front.map(profile)}
          </div>
        )}
        {!!other.length && (
          <details className="group">
            <summary className="flex min-h-12 cursor-pointer list-none items-center gap-2 text-subheadline text-muted-foreground [&::-webkit-details-marker]:hidden">
              {t("systems.sharedMembers")}{" "}
              <ChevronDown
                aria-hidden
                size={16}
                className="group-open:rotate-180"
              />
            </summary>
            <div className="grid gap-x-3 sm:grid-cols-2">
              {other.map(profile)}
            </div>
          </details>
        )}
      </div>
    </article>
  );
}
