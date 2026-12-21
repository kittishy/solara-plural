"use client";

import { TabPage } from "@/components/layout/TabPage";

import useSWR, { mutate } from "swr";
import { useEffect, useRef, useState } from "react";
import {
  FriendRow,
  SystemAvatar,
  type Friend,
  type SystemSummary,
} from "@/components/friends/FriendRow";
import { listCopy } from "@/components/friends/list-copy";
import { friendCopy } from "@/components/friends/copy";
import {
  SharingEditor,
  type sharingRequest,
  type ShareSettings,
  type SharingMember,
} from "@/components/friends/SharingEditor";
import {
  useAccountType,
  useDashboardSystemId,
} from "@/components/providers/AccountTypeProvider";
import { ErrorState } from "@/components/ui/ErrorState";
import { useShareExpiry } from "@/lib/use-share-expiry";
import type { VisibleFriendMember } from "@/lib/friend-visibility";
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

type FriendTab = "friends" | "received" | "sent" | "blocked";

export default function FriendsPage() {
  const systemId = useDashboardSystemId();
  const accountType = useAccountType();
  const { t, language } = useLanguage();
  const text = friendCopy(language);
  const copy = listCopy[language];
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

  const [tab, setTab] = useState<FriendTab>("friends");
  const filters = useRef<Partial<Record<FriendTab, HTMLButtonElement | null>>>(
    {},
  );
  const emailField = useRef<HTMLInputElement>(null);
  const [unblocking, setUnblocking] = useState(false);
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
    const selected = params.get("tab");
    if (
      selected === "received" ||
      selected === "sent" ||
      selected === "blocked"
    )
      setTab(selected);
    if (params.get("invite") === "1") setShowInvite(true);
  }, []);

  useEffect(() => {
    if (!showInvite) return;
    const frame = requestAnimationFrame(() => emailField.current?.focus());
    return () => cancelAnimationFrame(frame);
  }, [showInvite]);

  function openInvite() {
    setInviteError("");
    setShowInvite(true);
  }

  function chooseTab(next: FriendTab) {
    if (next !== tab) selection();
    setTab(next);
    filters.current[next]?.focus();
  }

  function restoreListFocus() {
    // The disabled action may have lost focus while the request was in flight.
    // Respect any navigation that happened before the response arrived.
    const filter = filters.current[tab];
    if (
      document.activeElement === document.body &&
      filter?.getAttribute("aria-pressed") === "true"
    ) {
      filter.focus();
    }
  }

  async function sendRequest(e: React.FormEvent) {
    e.preventDefault();
    if (sending) return;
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
        setInviteError(
          res.status === 409
            ? copy.duplicate
            : res.status === 429
              ? copy.retryLater
              : t("friends.sendError"),
        );
        return;
      }
      setInviteEmail("");
      setInviteMessage("");
      setShowInvite(false);
      const accepted = json.data?.autoAccepted === true;
      const destination = accepted ? "friends" : "sent";
      setTab(destination);
      requestAnimationFrame(() => filters.current[destination]?.focus());
      showToast(accepted ? copy.connected : copy.sentNotice, "success");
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
    if (action !== "accept") selection();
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
      if (!res.ok) {
        showToast(t("common.error"), "error");
      } else {
        if (action === "accept") success();
        showToast(
          action === "accept"
            ? copy.connected
            : action === "cancel"
              ? copy.canceled
              : copy.declined,
          "success",
        );
        restoreListFocus();
      }
    } catch {
      showToast(t("common.error"), "error");
    }
    void mutate(swrKeys.friends);
    setRespondingId(null);
  }

  async function unblock(blockedId: string) {
    if (unblocking) return;
    setUnblocking(true);
    selection();
    try {
      const res = await fetch(`/api/friends/blocks/${blockedId}`, {
        method: "DELETE",
        headers: mutationHeaders(systemId),
        credentials: "same-origin",
      });
      if (!res.ok) showToast(t("common.error"), "error");
      else {
        showToast(copy.unblocked, "success");
        restoreListFocus();
      }
    } catch {
      showToast(t("common.error"), "error");
    } finally {
      setUnblocking(false);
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
        requestAnimationFrame(() => filters.current.friends?.focus());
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
  const hasCounts = tabs.some((item) => item.count > 0);
  const noResults = {
    friends: [t("friends.noFriends"), t("friends.emptyDescription")],
    received: [t("friends.noReceived"), copy.noReceived],
    sent: [t("friends.noSent"), copy.noSent],
    blocked: [t("friends.noBlocked"), copy.noBlocked],
  }[tab];
  const showRequests = tab === "friends" && incoming.length > 0;
  const emptyAction = showRequests
    ? { label: copy.viewRequests, run: () => chooseTab("received") }
    : tab === "blocked"
      ? { label: copy.viewFriends, run: () => chooseTab("friends") }
      : { label: t("friends.inviteTitle"), run: openInvite };

  return (
    <TabPage
      busy={isLoading}
      className="solara-tab-page mx-auto w-full max-w-3xl sm:px-4 [overflow-anchor:none]"
      onClickCapture={rememberPosition}
    >
      <header className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 px-4 pb-3 pt-[max(3rem,var(--safe-top))]">
        <LargeTitle className="px-0">{t("friends.title")}</LargeTitle>
        <Button
          size="sm"
          className="min-h-12 max-w-full whitespace-normal bg-[color:color-mix(in_srgb,hsl(var(--primary))_92%,black)]"
          onClick={openInvite}
          aria-haspopup="dialog"
        >
          <UserPlus size={18} aria-hidden />
          {t("friends.addFriend")}
        </Button>
      </header>

      <div
        role="group"
        aria-label={copy.filters}
        className="mx-4 mb-4 grid grid-cols-4 border-b border-[var(--separator)] max-[374px]:grid-cols-2"
        onKeyDown={(event) => {
          const index = tabs.findIndex(
            (item) => filters.current[item.id] === event.target,
          );
          if (index === -1 || event.altKey || event.ctrlKey || event.metaKey)
            return;
          const next = {
            ArrowRight: (index + 1) % tabs.length,
            ArrowLeft: (index + tabs.length - 1) % tabs.length,
            Home: 0,
            End: tabs.length - 1,
          }[event.key];
          if (typeof next !== "number") return;
          event.preventDefault();
          chooseTab(tabs[next].id);
        }}
      >
        {tabs.map((item) => (
          <button
            key={item.id}
            type="button"
            id={"friend-tab-" + item.id}
            ref={(button) => {
              filters.current[item.id] = button;
            }}
            aria-pressed={tab === item.id}
            aria-controls="friends-list"
            aria-label={
              (item.id === "friends" ? item.label : copy[item.id]) +
              (item.count ? " (" + item.count + ")" : "")
            }
            onClick={() => chooseTab(item.id)}
            className={cn(
              "flex min-h-12 min-w-0 justify-center text-sm focus-visible:outline-offset-[-2px] sm:text-subheadline",
              tab === item.id
                ? "font-bold text-foreground"
                : "font-medium text-muted-foreground hover:text-foreground",
            )}
          >
            <span
              className={cn(
                "flex max-w-full flex-col items-center justify-center border-b-2 py-1 [overflow-wrap:anywhere] sm:flex-row sm:flex-wrap sm:gap-x-1.5",
                tab === item.id ? "border-ios-blue" : "border-transparent",
              )}
            >
              {item.label}
              {hasCounts && (
                <span
                  className={cn(
                    "min-h-4 text-xs tabular-nums",
                    !item.count && "sm:hidden",
                    item.id === "received" && "solara-link font-bold",
                  )}
                >
                  {item.count || null}
                </span>
              )}
            </span>
          </button>
        ))}
      </div>

      <section
        id="friends-list"
        aria-labelledby={"friend-tab-" + tab}
        className="px-4"
      >
        {canShare && tab === "friends" && friends.length > 0 && (
          <p className="mb-2 text-footnote text-muted-foreground">
            {copy.manage}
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
        {error || (!isLoading && !data) ? (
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
        ) : !tabs.find((item) => item.id === tab)?.count ? (
          <div className="py-6 sm:py-10">
            <h2 className="text-headline font-semibold">{noResults[0]}</h2>
            {!showRequests && (
              <p className="mt-1 text-subheadline text-muted-foreground">
                {noResults[1]}
              </p>
            )}
            <button
              type="button"
              className="solara-link mt-2 min-h-12 text-left font-semibold"
              onClick={emptyAction.run}
              aria-haspopup={
                emptyAction.run === openInvite ? "dialog" : undefined
              }
            >
              {emptyAction.label}
            </button>
          </div>
        ) : tab === "friends" ? (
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
        ) : tab === "received" ? (
          incoming.map((r) => (
            <div
              key={r.requestId}
              className="flex flex-wrap items-center gap-x-3 border-b border-border py-3 last:border-0"
            >
              <SystemAvatar system={r.from} />
              <div className="min-w-0 flex-1 [overflow-wrap:anywhere]">
                <p className="text-body font-semibold">{r.from.name}</p>
                {r.message && (
                  <p className="mt-1 whitespace-pre-wrap text-subheadline text-muted-foreground">
                    {r.message}
                  </p>
                )}
              </div>
              <div className="mt-2 flex w-full flex-wrap justify-end gap-x-5 gap-y-1 sm:mt-0 sm:w-auto">
                <button
                  onClick={() => respondRequest(r.requestId, "decline")}
                  disabled={respondingId !== null}
                  className="inline-flex min-h-12 items-center gap-1.5 text-subheadline font-semibold disabled:opacity-50"
                  aria-label={t("friends.reject") + " · " + r.from.name}
                >
                  <X size={16} aria-hidden />
                  {t("friends.reject")}
                </button>
                <button
                  onClick={() => respondRequest(r.requestId, "accept")}
                  disabled={respondingId !== null}
                  className="solara-link inline-flex min-h-12 items-center gap-1.5 text-subheadline font-bold disabled:opacity-50"
                  aria-label={t("friends.accept") + " · " + r.from.name}
                  aria-describedby={
                    canShare || r.from.accountType === "system"
                      ? "friend-accept-info"
                      : undefined
                  }
                >
                  <Check size={17} strokeWidth={2.5} aria-hidden />
                  {t("friends.accept")}
                </button>
              </div>
            </div>
          ))
        ) : tab === "sent" ? (
          outgoing.map((r) => (
            <div
              key={r.requestId}
              className="flex items-center gap-3 border-b border-border py-3 last:border-0"
            >
              <SystemAvatar system={r.to} />
              <div className="min-w-0 flex-1 [overflow-wrap:anywhere]">
                <p className="text-body font-semibold">{r.to.name}</p>
                <p className="text-footnote text-muted-foreground">
                  {t("friends.waitingReply")}
                </p>
              </div>
              <button
                onClick={() => respondRequest(r.requestId, "cancel")}
                disabled={respondingId !== null}
                aria-label={t("friends.cancel") + " · " + r.to.name}
                className="solara-danger min-h-12 text-subheadline font-semibold disabled:opacity-50"
              >
                {t("friends.cancel")}
              </button>
            </div>
          ))
        ) : (
          blockedByMe.map((b) => (
            <div
              key={b.system.id}
              className="flex items-center gap-3 border-b border-border py-3 last:border-0"
            >
              <Ban
                size={20}
                className="shrink-0 text-muted-foreground"
                aria-hidden
              />
              <p className="min-w-0 flex-1 text-body font-semibold [overflow-wrap:anywhere]">
                {b.system.name}
              </p>
              <button
                onClick={() => unblock(b.system.id)}
                disabled={unblocking}
                aria-label={t("friends.unblock") + " · " + b.system.name}
                className="solara-link min-h-12 text-subheadline font-semibold disabled:opacity-50"
              >
                {t("friends.unblock")}
              </button>
            </div>
          ))
        )}
      </section>

      {/* Invite sheet */}
      <BottomSheet
        open={showInvite}
        onClose={() => {
          if (!sending) setShowInvite(false);
        }}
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
                ref={emailField}
                autoComplete="off"
                aria-describedby={inviteError ? "invite-error" : undefined}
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
            <p
              id="invite-error"
              role="alert"
              className="solara-danger text-subheadline"
            >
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
            <p
              role="alert"
              className="solara-danger text-subheadline text-center"
            >
              {removeError}
            </p>
          )}
          <div className="flex flex-col gap-2">
            <Button
              variant="destructive"
              className="w-full bg-[#b42632]"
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

type SharingPayload = {
  defaultShare: ShareSettings;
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
  const currentShare = useShareExpiry(data?.preview ?? []);
  const preview = (data?.preview ?? []).filter(currentShare);

  async function save({ method, body }: ReturnType<typeof sharingRequest>) {
    if (saving) return false;
    setSaving(true);
    try {
      const response = await fetch(endpoint, {
        method,
        credentials: "same-origin",
        headers: {
          "Content-Type": "application/json",
          ...mutationHeaders(systemId),
        },
        body: JSON.stringify(body),
      });
      if (!response.ok) throw new Error();
      await reload();
      showToast(text("saved"));
      void mutate(swrKeys.friends);
      return true;
    } catch {
      showToast(t("common.saveError"));
      return false;
    } finally {
      setSaving(false);
    }
  }

  return (
    <BottomSheet open onClose={onClose} title={t("sharing.title")}>
      {isLoading ? (
        <Skeleton className="h-16 rounded-ios-lg" />
      ) : error ||
        !data?.defaultShare ||
        data.ownerId !== systemId ||
        data.friend.id !== friend.id ? (
        <Button onClick={() => void reload()}>{t("common.retry")}</Button>
      ) : (
        <div className="flex flex-col gap-4">
          <details className="border-b border-[var(--separator)]">
            <summary className="min-h-12 cursor-pointer py-3 font-semibold text-subheadline">
              {t("sharing.preview", { name: friend.name })} · {preview.length}
            </summary>
            {!preview.length && (
              <p className="pb-3 text-muted-foreground text-footnote">
                {t("sharing.empty")}
              </p>
            )}
            <ul className="max-h-48 overflow-auto divide-y divide-border/50">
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
                        <span className="ml-2 font-semibold text-foreground">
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
          </details>
          <SharingEditor
            members={data.members}
            defaultShare={data.defaultShare}
            saving={saving}
            onSave={save}
          />
        </div>
      )}
    </BottomSheet>
  );
}
