"use client";

import { useContext, useId, useRef, useState } from "react";
import { TabPositions } from "@/components/navigation/TabPositions";
import { profileLabels, splitVisibleFront } from "./friend-display";
import {
  ChevronDown,
  ChevronRight,
  Ellipsis,
  Shield,
  UserMinus,
} from "lucide-react";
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
  friendshipId?: string;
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
// Keep list height stable on return from a profile. Only remember expanded
// friendship IDs for this dashboard visit, never member names or profiles.
const expanded = new WeakMap<object, Set<string>>();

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
  const { t, language } = useLanguage();
  const labels = profileLabels[language];
  const tabs = useContext(TabPositions);
  const { friendshipId } = friend;
  const [panel, setPanel] = useState<"members" | "more" | null>(() =>
    tabs && friendshipId && expanded.get(tabs)?.has(friendshipId)
      ? "members"
      : null,
  );
  const membersButton = useRef<HTMLButtonElement>(null);
  const moreButton = useRef<HTMLButtonElement>(null);
  const id = useId();

  function toggle(section: "members" | "more") {
    const next = panel === section ? null : section;
    if (tabs && friendshipId) {
      if (next === "members") {
        const ids = expanded.get(tabs) ?? new Set<string>();
        ids.add(friendshipId);
        expanded.set(tabs, ids);
      } else expanded.get(tabs)?.delete(friendshipId);
    }
    setPanel(next);
  }

  const path = "/systems/" + encodeURIComponent(friend.id);
  const grants =
    friend.accountType === "system" ? (friend.sharedMembers ?? []) : [];
  const isActive = useShareExpiry(grants);
  const { front, other } = splitVisibleFront(
    grants.filter(isActive),
    friend.currentFront?.members.map((m) => m.id) ?? [],
  );
  function profile(m: FrontMember) {
    return (
      <LocalizedLink
        key={m.id}
        prefetch={false}
        href={path + "#member-" + encodeURIComponent(m.id)}
        className="solara-link flex min-h-12 min-w-0 max-w-full items-center gap-2 rounded-ios-sm text-subheadline font-semibold hover:underline"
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
            className="grid size-7 shrink-0 place-items-center rounded-full bg-secondary text-footnote text-foreground"
            style={
              m.color && /^#[\da-f]{6}$/i.test(m.color)
                ? { backgroundColor: m.color + "28" }
                : undefined
            }
          >
            {Array.from(m.name)[0]}
          </span>
        )}
        <span className="min-w-0 [overflow-wrap:anywhere]"><span className="sr-only">{labels.view} · </span>{m.name}</span>
        <ChevronRight
          aria-hidden
          size={16}
          className="shrink-0 text-muted-foreground"
        />
      </LocalizedLink>
    );
  }

  const hasActions = canShare || other.length > 0;
  const options = (
    <button
      type="button"
      ref={moreButton}
      aria-label={labels.more + " · " + friend.name}
      title={labels.more}
      aria-expanded={panel === "more"}
      aria-controls={id + "-more"}
      className="ml-auto grid size-12 shrink-0 place-items-center rounded-ios-md text-muted-foreground hover:bg-secondary aria-expanded:bg-secondary aria-expanded:text-foreground"
      onClick={() => toggle("more")}
    >
      <Ellipsis aria-hidden size={22} />
    </button>
  );

  return (
    <article
      className="border-b border-[var(--separator)] py-3 last:border-0"
      onKeyDown={(event) => {
        if (event.key !== "Escape" || !panel) return;
        event.stopPropagation();
        toggle(panel);
        (panel === "more" ? moreButton : membersButton).current?.focus();
      }}
    >
      <div className="flex items-center gap-2">
        <LocalizedLink
          href={path}
          prefetch={false}
          className="solara-row flex min-h-12 min-w-0 flex-1 items-center gap-3 rounded-ios-md"
        >
          <SystemAvatar system={friend} />
          <span className="min-w-0 flex-1">
            <span className="block text-body font-bold [overflow-wrap:anywhere]">
              <span className="sr-only">{labels.view} · </span>{friend.name}
            </span>
            {friend.description && (
              <span className="block truncate text-footnote text-muted-foreground">
                {friend.description}
              </span>
            )}
          </span>
          <ChevronRight
            aria-hidden
            size={20}
            className="solara-link mr-3 shrink-0"
          />
        </LocalizedLink>
        {!hasActions && options}
      </div>
      <div className="sm:pl-14">
        {front.length > 0 && (
          <div className="flex flex-wrap items-center gap-x-4">
            <span className="text-footnote font-semibold text-muted-foreground">
              {t("sharing.front")}
            </span>
            {front.map(profile)}
          </div>
        )}
        {hasActions && (
          <div className="flex flex-wrap items-center gap-x-3 sm:gap-x-6">
            {other.length > 0 && (
              <button
                type="button"
                ref={membersButton}
                aria-expanded={panel === "members"}
                aria-controls={id + "-members"}
                aria-label={labels.members + " · " + friend.name}
                onClick={() => toggle("members")}
                className="solara-link flex min-h-12 items-center gap-1 rounded-ios-sm text-subheadline font-semibold hover:underline"
              >
                {labels.members}
                <ChevronDown
                  aria-hidden
                  size={16}
                  className={panel === "members" ? "rotate-180" : undefined}
                />
              </button>
            )}
            {canShare && (
              <button
                type="button"
                aria-label={labels.share + " · " + friend.name}
                aria-haspopup="dialog"
                title={t("sharing.title")}
                className="solara-link flex min-h-12 items-center gap-1.5 rounded-ios-sm text-subheadline font-semibold hover:underline"
                onClick={onShare}
              >
                <Shield aria-hidden size={17} />
                <span>{labels.share}</span>
              </button>
            )}
            {options}
          </div>
        )}
        {other.length > 0 && (
          <div id={id + "-members"} hidden={panel !== "members"}>
            <div className="grid gap-x-3 sm:grid-cols-2">
              {other.map(profile)}
            </div>
          </div>
        )}
        <div id={id + "-more"} hidden={panel !== "more"}>
          {panel === "more" && (
            <button
              type="button"
              aria-label={t("friends.removeFriend") + " · " + friend.name}
              aria-haspopup="dialog"
              className="solara-danger ml-auto flex min-h-12 items-center gap-2 rounded-ios-sm text-subheadline font-semibold"
              onClick={() => {
                setPanel(null);
                moreButton.current?.focus();
                onRemove();
              }}
            >
              <UserMinus aria-hidden size={18} />
              {t("friends.removeFriend")}
            </button>
          )}
        </div>
      </div>
    </article>
  );
}
