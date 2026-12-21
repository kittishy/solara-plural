"use client";
import { useEffect, useState } from "react";
import { ChevronRight, Search } from "lucide-react";
import { useLanguage } from "@/components/providers/LanguageProvider";
import DynamicAvatarImage from "@/components/ui/DynamicAvatarImage";
import type { VisibleFriendMember } from "@/lib/friend-visibility";
import { useShareExpiry } from "@/lib/use-share-expiry";
import { profileLabels, splitVisibleFront } from "./friend-display";
import { friendCopy } from "./copy";

function MemberDetail({ member }: { member: VisibleFriendMember }) {
  const { language, t } = useLanguage();
  const text = friendCopy(language);
  const color =
    member.color && /^#[\da-f]{6}$/i.test(member.color) ? member.color : null;
  const hasFields =
    member.role ||
    member.description ||
    member.tags.length ||
    color ||
    member.pronouns ||
    member.avatarUrl;
  return (
    <details
      id={"member-" + member.id}
      className="group scroll-mt-20 [overflow-wrap:anywhere]"
    >
      <summary className="solara-row flex min-h-16 cursor-pointer list-none items-center gap-3 rounded-ios-md py-2.5 [&::-webkit-details-marker]:hidden">
        <span
          aria-hidden
          className="flex h-11 w-11 shrink-0 items-center justify-center overflow-hidden rounded-full bg-secondary text-lg font-semibold"
          style={color ? { backgroundColor: color + "28" } : undefined}
        >
          {member.avatarUrl ? (
            <DynamicAvatarImage
              src={member.avatarUrl}
              alt=""
              className="size-full object-cover"
            />
          ) : (
            Array.from(member.name)[0]?.toLocaleUpperCase(language)
          )}
        </span>
        <span className="min-w-0 flex-1">
          <span className="block text-body font-semibold">
            <span className="sr-only">{profileLabels[language].view} · </span>
            {member.name}
          </span>
          {member.pronouns && (
            <span className="block text-footnote text-muted-foreground group-open:hidden">
              <span className="sr-only">{text("pronouns")} </span>
              {member.pronouns}
            </span>
          )}
        </span>
        <ChevronRight
          aria-hidden
          size={20}
          className="solara-link mr-3 shrink-0 group-open:rotate-90"
        />
      </summary>
      <div className="grid gap-3 pb-5 pt-1 text-subheadline sm:pl-14">
        {member.avatarUrl && (
          <DynamicAvatarImage
            src={member.avatarUrl}
            alt={member.name}
            size={180}
            className="h-32 w-32 rounded-ios-lg object-cover"
          />
        )}
        {member.description && (
          <p className="max-w-prose whitespace-pre-wrap text-body">
            {member.description}
          </p>
        )}
        {(member.pronouns ||
          member.role ||
          color ||
          member.tags.length > 0) && (
          <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-5 gap-y-2">
            {member.pronouns && (
              <>
                <dt className="text-muted-foreground">{text("pronouns")}</dt>
                <dd>{member.pronouns}</dd>
              </>
            )}
            {member.role && (
              <>
                <dt className="text-muted-foreground">{text("role")}</dt>
                <dd>{member.role}</dd>
              </>
            )}
            {member.tags.length > 0 && (
              <>
                <dt className="text-muted-foreground">{text("tags")}</dt>
                <dd>{member.tags.join(" · ")}</dd>
              </>
            )}
            {color && (
              <>
                <dt className="text-muted-foreground">{text("color")}</dt>
                <dd className="flex items-center gap-2">
                  <span
                    aria-hidden
                    className="size-4 rounded-full border border-border"
                    style={{ backgroundColor: color }}
                  />
                  {color}
                </dd>
              </>
            )}
          </dl>
        )}
        {!hasFields && (
          <p className="text-muted-foreground">{text("minimal")}</p>
        )}
        {member.expiresAt && (
          <p className="text-footnote text-muted-foreground">
            {t("sharing.until", {
              date: new Date(member.expiresAt).toLocaleString(language),
            })}
          </p>
        )}
      </div>
    </details>
  );
}

export function SharedProfiles({
  members,
  frontIds,
}: {
  members: VisibleFriendMember[];
  frontIds: string[];
}) {
  const { t, language } = useLanguage();
  const text = friendCopy(language);
  const isActive = useShareExpiry(members);
  const [query, setQuery] = useState("");
  const active = members.filter(isActive);
  useEffect(() => {
    const reveal = () => {
      if (!location.hash.startsWith("#member-")) return;
      let id: string;
      try {
        id = decodeURIComponent(location.hash.slice(1));
      } catch {
        return;
      }
      const target = document.getElementById(id);
      if (!(target instanceof HTMLDetailsElement)) return;
      target.open = true;
      target.querySelector("summary")?.focus({ preventScroll: true });
      target.scrollIntoView({ block: "nearest" });
    };
    reveal();
    window.addEventListener("hashchange", reveal);
    return () => window.removeEventListener("hashchange", reveal);
  }, []);
  if (!active.length)
    return (
      <p className="text-subheadline text-muted-foreground">{text("empty")}</p>
    );
  const filter = query.trim().toLocaleLowerCase(language);
  const matches = active.filter((m) =>
    m.name.toLocaleLowerCase(language).includes(filter),
  );
  const { front, other } = splitVisibleFront(matches, frontIds);
  function group(label: string, items: VisibleFriendMember[]) {
    if (!items.length) return null;
    return (
      <section aria-label={label}>
        <h2 className="border-b border-[var(--separator)] pb-2 text-headline font-bold">
          {label}
        </h2>
        <div className="divide-y divide-[var(--separator)]">
          {items.map((member) => (
            <MemberDetail key={member.id} member={member} />
          ))}
        </div>
      </section>
    );
  }
  return (
    <div className="grid gap-5">
      {(active.length > 5 || query) && (
        <label className="flex min-h-12 items-center gap-2 rounded-ios-md bg-secondary px-3 text-muted-foreground">
          <Search aria-hidden size={18} />
          <input
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            aria-label={text("search")}
            placeholder={text("search")}
            className="min-h-12 min-w-0 flex-1 bg-transparent text-body text-foreground"
          />
        </label>
      )}
      {group(t("front.currentlyFronting"), front)}
      {group(t("systems.sharedMembers"), other)}
      {!matches.length && <p role="status">{text("noMatch")}</p>}
      <p className="text-footnote text-muted-foreground">{text("shared")}</p>
    </div>
  );
}
