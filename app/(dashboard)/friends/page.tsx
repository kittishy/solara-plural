"use client";

import { TabPage } from "@/components/layout/TabPage";

import useSWR, { mutate } from "swr";
import { useEffect, useState } from "react";
import {
  FriendRow,
  SystemAvatar,
  type Friend,
  type SystemSummary,
} from "@/components/friends/FriendRow";
import { friendCopy, profileFields } from "@/components/friends/copy";
import {
  defaultFieldVisibilityForLevel,
  type FriendMemberFieldVisibility,
} from "@/lib/friends";
import {
  useAccountType,
  useDashboardSystemId,
} from "@/components/providers/AccountTypeProvider";
import { ErrorState } from "@/components/ui/ErrorState";
import { useShareExpiry } from "@/lib/use-share-expiry";
import type {
  FriendSharePresetId,
  VisibleFriendMember,
} from "@/lib/friend-visibility";
import {
  UserPlus,
  Check,
  X,
  Ban,
  Users as UsersIcon,
  Mail,
  UserMinus,
} from "lucide-react";
import { LargeTitle } from "@/components/layout/NavBar";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Skeleton } from "@/components/ui/skeleton";
import { EmptyState } from "@/components/ui/EmptyState";
import { BottomSheet } from "@/components/glass/BottomSheet";
import { apiFetcher, swrKeys } from "@/lib/swr";
import DynamicAvatarImage from "@/components/ui/DynamicAvatarImage";
import { cn } from "@/lib/utils";
import { useHaptics } from "@/lib/haptics";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { useToast } from "@/components/providers/ToastProvider";
import { useListPosition } from "@/components/navigation/useListPosition";

function mutationHeaders(systemId: string | undefined): Record<string, string> {
  return systemId ? { "X-Solara-System": systemId } : {};
}

type FriendsPayload = {
  account?: { id: string; accountType: string };
  friends: (Friend & { friendshipId: string })[];
  incomingRequests: {
    requestId: string;
    from: SystemSummary;
    message?: string | null;
    createdAt: string;
  }[];
  outgoingRequests: {
    requestId: string;
    to: SystemSummary;
    message?: string | null;
    createdAt: string;
  }[];
  blocks: {
    blockedByMe: { system: SystemSummary; createdAt: string }[];
    blockedMe: { system: SystemSummary; createdAt: string }[];
  };
};

export default function FriendsPage() {
  const systemId = useDashboardSystemId();
  const accountType = useAccountType();
  const { t, language } = useLanguage();
  const text = friendCopy(language);
  const { showToast } = useToast();
  const { success, selection } = useHaptics();
  const {
    data: result,
    isLoading,
    error,
    mutate: refresh,
  } = useSWR<FriendsPayload>(swrKeys.friends, apiFetcher, {
    revalidateOnMount: true,
    dedupingInterval: 0,
    keepPreviousData: false,
    refreshInterval: 30_000,
  });
  const data =
    !error && (!systemId || result?.account?.id === systemId)
      ? result
      : undefined;
  const canShare =
    accountType === "system" && data?.account?.accountType === "system";
  const { rememberPosition } = useListPosition("friends", Boolean(data));

  const [tab, setTab] = useState<"friends" | "received" | "sent" | "blocked">(
    "friends",
  );
  const [showInvite, setShowInvite] = useState(false);
  const [inviteEmail, setInviteEmail] = useState("");
  const [inviteMessage, setInviteMessage] = useState("");
  const [sending, setSending] = useState(false);
  const [inviteError, setInviteError] = useState("");
  const [sharingFriend, setSharingFriend] = useState<{
    id: string;
    name: string;
  } | null>(null);
  const [removingFriend, setRemovingFriend] = useState<{
    id: string;
    name: string;
  } | null>(null);
  const [removing, setRemoving] = useState(false);
  const [removeError, setRemoveError] = useState("");
  const [respondingId, setRespondingId] = useState<string | null>(null);

  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    if (params.get("tab") === "received") setTab("received");
    if (params.get("invite") === "1") setShowInvite(true);
  }, []);
  async function sendRequest(e: React.FormEvent) {
    e.preventDefault();
    setInviteError("");
    setSending(true);
    try {
      const res = await fetch("/api/friends", {
        method: "POST",
        credentials: "same-origin",
        headers: {
          "Content-Type": "application/json",
          ...mutationHeaders(systemId),
        },
        body: JSON.stringify({
          email: inviteEmail.trim(),
          message: inviteMessage.trim() || undefined,
        }),
      });
      const json = await res.json();
      if (!res.ok || !json.success) {
        setInviteError(t("friends.sendError"));
        return;
      }
      setInviteEmail("");
      setInviteMessage("");
      setShowInvite(false);
      success();
      void mutate(swrKeys.friends);
    } catch {
      setInviteError(t("friends.sendError"));
    } finally {
      setSending(false);
    }
  }

  async function respondRequest(
    id: string,
    action: "accept" | "decline" | "cancel",
  ) {
    // In-flight guard: without it, tapping Accept+Decline (or double-tapping)
    // fires two POSTs for one request. The server now claims atomically, but
    // the UI should not offer contradictory actions mid-flight either.
    if (respondingId) return;
    setRespondingId(id);
    // Accepting a friend is a happy commit; declining is a lighter tick.
    if (action === "accept") success();
    else selection();
    try {
      const res = await fetch(`/api/friends/requests/${id}`, {
        method: "POST",
        credentials: "same-origin",
        headers: {
          "Content-Type": "application/json",
          ...mutationHeaders(systemId),
        },
        body: JSON.stringify({ action }),
      });
      if (!res.ok) showToast(t("common.error"));
    } catch {
      showToast(t("common.error"));
    }
    void mutate(swrKeys.friends);
    setRespondingId(null);
  }

  async function unblock(blockedId: string) {
    selection();
    try {
      const res = await fetch(`/api/friends/blocks/${blockedId}`, {
        method: "DELETE",
        headers: mutationHeaders(systemId),
        credentials: "same-origin",
      });
      if (!res.ok) showToast(t("common.error"));
    } catch {
      showToast(t("common.error"));
    }
    void mutate(swrKeys.friends);
  }

  function resetRemoveState() {
    setRemovingFriend(null);
    setRemoveError("");
  }

  async function removeFriend(friendSystemId: string) {
    setRemoving(true);
    setRemoveError("");
    try {
      const res = await fetch(`/api/friends/${friendSystemId}`, {
        method: "DELETE",
        headers: mutationHeaders(systemId),
        credentials: "same-origin",
      });
      if (res.ok) {
        // A firmer tick to confirm a connection was undone.
        selection();
        setRemovingFriend(null);
        void mutate("/api/friends/" + friendSystemId, undefined, {
          revalidate: false,
        });
        void mutate("/api/friends/sharing/" + friendSystemId, undefined, {
          revalidate: false,
        });
        void mutate(swrKeys.friends);
      } else {
        setRemoveError(t("friends.removeError"));
      }
    } catch (err) {
      console.error("Failed to remove friend", err);
      setRemoveError(t("friends.removeError"));
    } finally {
      setRemoving(false);
    }
  }

  const friends = data?.friends ?? [];
  const incoming = data?.incomingRequests ?? [];
  const outgoing = data?.outgoingRequests ?? [];
  const blockedByMe = data?.blocks?.blockedByMe ?? [];

  const tabs = [
    { id: "friends", label: t("friends.friends"), count: friends.length },
    { id: "received", label: t("friends.received"), count: incoming.length },
    { id: "sent", label: t("friends.sent"), count: outgoing.length },
    { id: "blocked", label: t("friends.blocked"), count: blockedByMe.length },
  ] as const;

  return (
    <TabPage
      busy={isLoading}
      className="solara-tab-page mx-auto w-full max-w-3xl sm:px-4 [overflow-anchor:none]"
      onClickCapture={rememberPosition}
    >
      <div className="px-4 pt-14 pb-2 flex items-end justify-between">
        <LargeTitle className="px-0">{t("friends.title")}</LargeTitle>
        <Button
          size="icon"
          className="mb-1 size-12"
          onClick={() => setShowInvite(true)}
          aria-label={t("friends.inviteTitle")}
        >
          <UserPlus size={20} />
        </Button>
      </div>

      <div
        role="group"
        aria-label={t("friends.title")}
        className="mx-4 mb-4 flex flex-wrap justify-between gap-x-2 border-b border-[var(--separator)] max-[359px]:grid max-[359px]:grid-cols-2"
      >
        {tabs.map((tabItem) => (
          <button
            key={tabItem.id}
            type="button"
            aria-pressed={tab === tabItem.id}
            onClick={() => {
              if (tab !== tabItem.id) selection();
              setTab(tabItem.id);
            }}
            className={cn(
              "flex min-h-12 grow items-stretch justify-center text-[0.875rem] sm:text-subheadline",
              tab === tabItem.id
                ? "font-bold text-foreground"
                : "font-medium text-muted-foreground hover:text-foreground",
            )}
          >
            <span
              className={cn(
                "relative flex items-center justify-center border-b-2 py-1 sm:gap-1.5",
                tab === tabItem.id ? "border-ios-blue" : "border-transparent",
              )}
            >
              {tabItem.label}
              {tabItem.count > 0 && (
                <span className="sr-only text-xs tabular-nums sm:not-sr-only">
                  {tabItem.count}
                </span>
              )}
              {tabItem.id === "received" && tabItem.count > 0 && (
                <span
                  aria-hidden
                  className="absolute top-1 size-1.5 rounded-full bg-ios-blue sm:hidden"
                />
              )}
            </span>
          </button>
        ))}
      </div>

      {/* Content */}
      <div className="px-4">
        {canShare && tab === "friends" && friends.length > 0 && (
          <p className="mb-2 text-footnote text-muted-foreground">
            {text("manage")}
          </p>
        )}
        {tab === "received" &&
          incoming.length > 0 &&
          (canShare ||
            incoming.some(
              (request) => request.from.accountType === "system",
            )) && (
            <p
              id="friend-accept-info"
              className="mb-2 text-footnote text-muted-foreground"
            >
              {text(canShare ? "defaultNotice" : "singletNotice")}
            </p>
          )}
        {error ? (
          <ErrorState onRetry={() => refresh()} />
        ) : isLoading ? (
          <div className="p-4 flex flex-col gap-3">
            {[1, 2, 3].map((i) => (
              <div key={i} className="flex gap-3">
                <Skeleton className="w-10 h-10 rounded-full" />
                <Skeleton className="h-4 w-32" />
              </div>
            ))}
          </div>
        ) : tab === "friends" ? (
          friends.length === 0 ? (
            <EmptyState
              icon={UsersIcon}
              title={t("friends.noFriends")}
              description={t("friends.emptyDescription")}
              action={
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() => setShowInvite(true)}
                >
                  <UserPlus size={16} />
                  {t("friends.addFriend")}
                </Button>
              }
            />
          ) : (
            friends.map((f) => (
              <FriendRow
                key={f.friendshipId}
                friend={f}
                canShare={canShare}
                onShare={() => setSharingFriend({ id: f.id, name: f.name })}
                onRemove={() => {
                  setRemoveError("");
                  setRemovingFriend({ id: f.id, name: f.name });
                }}
              />
            ))
          )
        ) : tab === "received" ? (
          incoming.length === 0 ? (
            <EmptyState
              icon={Mail}
              title={t("friends.noReceived")}
              tint="var(--ios-green)"
            />
          ) : (
            incoming.map((r) => (
              <div
                key={r.requestId}
                className="flex items-center gap-3 px-4 py-3 border-b border-border/50 last:border-0"
              >
                <SystemAvatar system={r.from} />
                <div className="flex-1 min-w-0">
                  <p className="text-body font-semibold text-foreground truncate">
                    {r.from.name}
                  </p>
                  {r.message && (
                    <p className="text-caption-1 text-muted-foreground truncate">
                      “{r.message}”
                    </p>
                  )}
                </div>
                <button
                  onClick={() => respondRequest(r.requestId, "decline")}
                  disabled={respondingId !== null}
                  className="w-12 h-12 shrink-0 rounded-full bg-secondary flex items-center justify-center ios-press disabled:opacity-50"
                  aria-label={t("friends.reject") + " · " + r.from.name}
                >
                  <X size={16} />
                </button>
                <button
                  onClick={() => respondRequest(r.requestId, "accept")}
                  disabled={respondingId !== null}
                  className="w-12 h-12 shrink-0 rounded-full bg-ios-blue text-white flex items-center justify-center ios-press disabled:opacity-50"
                  aria-label={t("friends.accept") + " · " + r.from.name}
                  aria-describedby={
                    canShare || r.from.accountType === "system"
                      ? "friend-accept-info"
                      : undefined
                  }
                >
                  <Check size={16} strokeWidth={3} />
                </button>
              </div>
            ))
          )
        ) : tab === "sent" ? (
          outgoing.length === 0 ? (
            <EmptyState
              icon={UserPlus}
              title={t("friends.noSent")}
              tint="var(--ios-orange)"
            />
          ) : (
            outgoing.map((r) => (
              <div
                key={r.requestId}
                className="flex items-center gap-3 px-4 py-3 border-b border-border/50 last:border-0"
              >
                <SystemAvatar system={r.to} />
                <div className="flex-1 min-w-0">
                  <p className="text-body font-semibold text-foreground truncate">
                    {r.to.name}
                  </p>
                  <p className="text-caption-1 text-muted-foreground">
                    {t("friends.waitingReply")}
                  </p>
                </div>
                <button
                  onClick={() => respondRequest(r.requestId, "cancel")}
                  disabled={respondingId !== null}
                  className="min-h-12 text-subheadline text-ios-red ios-press disabled:opacity-50"
                >
                  {t("friends.cancel")}
                </button>
              </div>
            ))
          )
        ) : blockedByMe.length === 0 ? (
          <EmptyState
            icon={Ban}
            title={t("friends.noBlocked")}
            tint="var(--ios-gray)"
          />
        ) : (
          blockedByMe.map((b) => (
            <div
              key={b.system.id}
              className="flex items-center gap-3 px-4 py-3 border-b border-border/50 last:border-0"
            >
              <Ban size={20} className="text-ios-red flex-shrink-0" />
              <div className="flex-1 min-w-0">
                <p className="text-body font-semibold text-foreground truncate">
                  {b.system.name}
                </p>
              </div>
              <button
                onClick={() => unblock(b.system.id)}
                className="min-h-12 text-subheadline text-ios-blue ios-press"
              >
                {t("friends.unblock")}
              </button>
            </div>
          ))
        )}
      </div>

      {/* Invite sheet */}
      <BottomSheet
        open={showInvite}
        onClose={() => setShowInvite(false)}
        title={t("friends.inviteTitle")}
      >
        <form onSubmit={sendRequest} className="flex flex-col gap-4">
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="invite-email">{t("friends.emailLabel")}</Label>
            <div className="relative">
              <Mail
                size={16}
                className="absolute left-3 top-1/2 -translate-y-1/2 text-muted-foreground pointer-events-none"
              />
              <Input
                id="invite-email"
                type="email"
                value={inviteEmail}
                onChange={(e) => setInviteEmail(e.target.value)}
                placeholder={t("friends.emailPlaceholder")}
                required
                className="pl-9"
              />
            </div>
          </div>

          <div className="flex flex-col gap-1.5">
            <Label htmlFor="invite-message">{t("friends.messageLabel")}</Label>
            <textarea
              id="invite-message"
              value={inviteMessage}
              onChange={(e) => setInviteMessage(e.target.value)}
              rows={3}
              maxLength={280}
              placeholder={t("friends.messagePlaceholder")}
              className="min-h-[80px] px-4 py-3 rounded-ios-sm bg-[var(--ios-bg-secondary)] text-body resize-y focus:outline-none focus:ring-2 focus:ring-ios-blue"
            />
          </div>

          {accountType === "system" && (
            <p className="text-footnote text-muted-foreground">
              {text("defaultNotice")}
            </p>
          )}
          {inviteError && (
            <p className="text-subheadline text-ios-red text-center">
              {inviteError}
            </p>
          )}

          <Button
            type="submit"
            disabled={sending || !inviteEmail.trim()}
            className="w-full"
          >
            <UsersIcon size={16} />
            {sending ? t("friends.sending") : t("friends.sendRequest")}
          </Button>
        </form>
      </BottomSheet>

      {/* Per-friend sharing settings sheet */}
      {canShare &&
        sharingFriend &&
        friends.some((f) => f.id === sharingFriend.id) && (
          <SharingSheet
            friend={sharingFriend}
            onClose={() => setSharingFriend(null)}
          />
        )}

      {/* Remove friend confirmation sheet */}
      <BottomSheet
        open={!!removingFriend}
        onClose={() => {
          if (!removing) resetRemoveState();
        }}
        title={t("friends.removeConfirmTitle")}
      >
        <div className="flex flex-col gap-4">
          <p className="text-body text-muted-foreground text-center">
            {t("friends.removeConfirmMessage", {
              name: removingFriend?.name ?? "",
            })}
          </p>
          {removeError && (
            <p className="text-subheadline text-ios-red text-center">
              {removeError}
            </p>
          )}
          <div className="flex flex-col gap-2">
            <Button
              variant="destructive"
              className="w-full"
              disabled={removing}
              onClick={() => {
                if (removingFriend) void removeFriend(removingFriend.id);
              }}
            >
              <UserMinus size={16} />
              {removing
                ? t("friends.removing")
                : t("friends.removeConfirmAction")}
            </Button>
            <Button
              variant="secondary"
              className="w-full"
              disabled={removing}
              onClick={resetRemoveState}
            >
              {t("friends.cancel")}
            </Button>
          </div>
        </div>
      </BottomSheet>
    </TabPage>
  );
}

// ─── Sharing settings sheet ───────────────────────────────────────────────────

type SharingMember = {
  id: string;
  name: string;
  isArchived: boolean;
  fieldVisibility: FriendMemberFieldVisibility;
  expiresAt: string | null;
  visibility: "hidden" | "profile" | "full";
};

type SharingPayload = {
  ownerId: string;
  friend: { id: string; name: string };
  members: SharingMember[];
  preview: VisibleFriendMember[];
  frontIds: string[];
};

function SharingSheet({
  friend,
  onClose,
}: {
  friend: { id: string; name: string };
  onClose: () => void;
}) {
  const { t, language } = useLanguage();
  const { showToast } = useToast();
  const systemId = useDashboardSystemId();
  const text = friendCopy(language);
  const endpoint = `/api/friends/sharing/${friend.id}`;
  const {
    data,
    error,
    isLoading,
    mutate: reload,
  } = useSWR<SharingPayload>(endpoint, apiFetcher, {
    keepPreviousData: false,
    refreshInterval: 30000,
    revalidateOnMount: true,
  });
  const [saving, setSaving] = useState(false);
  const [memberId, setMemberId] = useState("*");
  const [fields, setFields] = useState(() =>
    defaultFieldVisibilityForLevel("hidden"),
  );
  const [duration, setDuration] = useState("");
  const [preset, setPreset] = useState<FriendSharePresetId | "custom" | null>(
    null,
  );
  const active = (data?.members ?? []).filter((m) => !m.isArchived);
  const currentShare = useShareExpiry(data?.preview ?? []);
  const preview = (data?.preview ?? []).filter(currentShare);

  const bulk = memberId === "*";
  const member = active.find((m) => m.id === memberId);
  const valid = !!preset && (bulk ? active.length > 0 : !!member);
  async function save() {
    if (!valid || saving) return;
    setSaving(true);
    try {
      const response = await fetch(endpoint, {
        method: bulk ? "PATCH" : "PUT",
        credentials: "same-origin",
        headers: {
          "Content-Type": "application/json",
          ...mutationHeaders(systemId),
        },
        body: JSON.stringify({
          ...(preset === "custom"
            ? { visibility: "profile", fieldVisibility: fields }
            : { preset }),
          memberId: bulk ? undefined : memberId,
          durationHours:
            preset === "private" || !duration ? null : Number(duration),
        }),
      });
      if (!response.ok) throw new Error();
      await reload();
      setMemberId("*");
      setDuration("");
      setFields(defaultFieldVisibilityForLevel("hidden"));
      setPreset(null);
      showToast(text("saved"));
      void mutate(swrKeys.friends);
    } catch {
      showToast(t("common.saveError"));
    } finally {
      setSaving(false);
    }
  }

  const choices = [
    ["private", t("sharing.hidden"), t("sharing.hiddenDesc")],
    ["essential", t("sharing.essential"), t("sharing.essentialDesc")],
    ["profile", t("sharing.profile"), t("sharing.profileDesc")],
    ["full", text("defaultFull"), t("sharing.fullDesc")],
  ] as const;
  const selectClass =
    "w-full rounded-ios-lg min-h-12 bg-secondary px-3 text-body text-foreground";

  return (
    <BottomSheet open onClose={onClose} title={t("sharing.title")}>
      {isLoading ? (
        <Skeleton className="h-16 rounded-ios-lg" />
      ) : error ||
        !data ||
        data.ownerId !== systemId ||
        data.friend.id !== friend.id ? (
        <Button onClick={() => void reload()}>{t("common.retry")}</Button>
      ) : (
        <div className="flex flex-col gap-4">
          <section
            aria-live="polite"
            className="border-b border-[var(--separator)] pb-3"
          >
            <h3 className="font-semibold text-body">
              {t("sharing.preview", { name: friend.name })}
            </h3>
            {!preview.length && (
              <p className="text-muted-foreground text-footnote">
                {t("sharing.empty")}
              </p>
            )}
            <ul className="max-h-32 overflow-auto divide-y divide-border/50">
              {preview.map((m) => (
                <li
                  key={m.id}
                  className="flex items-start gap-3 py-2 text-footnote"
                >
                  {m.avatarUrl && (
                    <DynamicAvatarImage
                      src={m.avatarUrl}
                      alt=""
                      className="rounded-full w-10 h-10 object-cover"
                    />
                  )}
                  <div className="min-w-0 break-words">
                    <p className="font-semibold">
                      {m.name} {m.pronouns}
                      {data.frontIds?.includes(m.id) && (
                        <span className="ml-2 text-ios-green">
                          {t("sharing.front")}
                        </span>
                      )}
                    </p>
                    {m.description && <p>{m.description}</p>}
                    <p className="text-muted-foreground">
                      {[m.role, ...m.tags, m.color].filter(Boolean).join(" · ")}
                    </p>
                    {m.expiresAt && (
                      <p>
                        {t("sharing.until", {
                          date: new Date(m.expiresAt).toLocaleString(language),
                        })}
                      </p>
                    )}
                  </div>
                </li>
              ))}
            </ul>
          </section>
          <fieldset disabled={saving} className="flex flex-col gap-3 min-w-0">
            <label className="flex flex-col gap-1 text-footnote font-semibold">
              {t("sharing.scope")}
              <select
                className={selectClass}
                value={memberId}
                onChange={(e) => {
                  setMemberId(e.target.value);
                  setDuration("");
                  setPreset(null);
                  const m = active.find((row) => row.id === e.target.value);
                  setFields(
                    m && currentShare(m)
                      ? { ...m.fieldVisibility, notes: false }
                      : defaultFieldVisibilityForLevel("hidden"),
                  );
                }}
              >
                <option value="*">
                  {t("sharing.all")} ({active.length})
                </option>
                {active.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.name}
                  </option>
                ))}
              </select>
            </label>
            <p className="text-footnote text-muted-foreground">
              {text("future")}
            </p>
            {(member || bulk) && (
              <fieldset className="divide-y divide-[var(--separator)]">
                <legend className="text-footnote font-semibold">
                  {text("permissions")}
                </legend>
                {choices.map(([id, label, description]) => (
                  <label
                    key={id}
                    className="flex min-h-12 cursor-pointer items-center gap-3 py-2"
                  >
                    <input
                      type="radio"
                      name="permissions"
                      className="size-5 shrink-0 accent-ios-blue"
                      checked={preset === id}
                      onChange={() => setPreset(id)}
                    />
                    <span>
                      <span className="block text-body font-semibold">
                        {label}
                      </span>
                      <span className="block text-footnote text-muted-foreground">
                        {description}
                      </span>
                    </span>
                  </label>
                ))}
                <label className="flex min-h-12 cursor-pointer items-center gap-3">
                  <input
                    type="radio"
                    name="permissions"
                    className="size-5 accent-ios-blue"
                    checked={preset === "custom"}
                    onChange={() => setPreset("custom")}
                  />
                  {text("custom")}
                </label>
              </fieldset>
            )}
            {preset === "custom" && (
              <div>
                <p className="text-footnote text-muted-foreground">
                  {text("customHelp")}
                </p>
                <div className="grid grid-cols-2">
                  {profileFields.map((field) => (
                    <label
                      key={field}
                      className="flex min-h-12 cursor-pointer items-center gap-2 text-subheadline"
                    >
                      <input
                        type="checkbox"
                        checked={fields[field]}
                        className="size-5 shrink-0 accent-ios-blue"
                        onChange={(e) =>
                          setFields({ ...fields, [field]: e.target.checked })
                        }
                      />
                      {text(field)}
                    </label>
                  ))}
                </div>
              </div>
            )}

            {preset && preset !== "private" && (
              <label className="flex flex-col gap-1 text-footnote font-semibold">
                {t("sharing.duration")}
                <select
                  className={selectClass}
                  value={duration}
                  onChange={(e) => setDuration(e.target.value)}
                >
                  <option value="1">{t("sharing.hour")}</option>
                  <option value="24">{t("sharing.day")}</option>
                  <option value="168">{t("sharing.week")}</option>
                  <option value="">{t("sharing.permanent")}</option>
                </select>
              </label>
            )}
            <p className="text-footnote text-muted-foreground">
              {preset !== "custom" &&
                preset !== "private" &&
                text("frontAccess")}{" "}
              {t("sharing.warning")}
            </p>
            {bulk && preset && (
              <p className="text-footnote font-semibold">{text("bulk")}</p>
            )}
            <Button disabled={!valid || saving} onClick={save}>
              {bulk ? text("applyAll") : t("common.save")}
            </Button>
          </fieldset>
        </div>
      )}
    </BottomSheet>
  );
}
