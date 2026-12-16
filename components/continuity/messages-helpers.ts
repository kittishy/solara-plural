import type { Language } from "@/lib/i18n";
import { panelCopy } from "./WorldsCopy";
/**
 * Helpers for the Messages (mailbox) panel.
 * Pure functions for filtering, sorting, polls, sketches, drafts, and validation.
 */

import type { RecordItem, ItemInput } from "./types";
import {
  isIsoDate,
  normalizeIsoDate,
  formatShortDate,
} from "./continuity-format";

/** Message kinds that belong to the mailbox. */
export const MESSAGE_KINDS = [
  "letter",
  "board",
  "poll",
  "thanks",
  "conditional",
] as const;

export type MessageKind = (typeof MESSAGE_KINDS)[number];

/** Checks if a kind string is one of the mailbox kinds. */
export function isMessageKind(kind: string): kind is MessageKind {
  return MESSAGE_KINDS.includes(kind as MessageKind);
}

/** Type guard for RecordItem that belongs to the mailbox. */
export function isMessageItem(item: RecordItem): item is RecordItem {
  return isMessageKind(item.kind);
}

/** Shape used by the message composer form. */
export type MessageDraft = {
  kind: MessageKind;
  title: string;
  body: string;
  memberId: string | null;
  date: string | null;
  pollOptions: string;
  sketch: string | null;
  pinned: boolean;
};

/** Returns an empty draft for a given kind. */
export function emptyMessageDraft(kind: MessageKind): MessageDraft {
  return {
    kind,
    title: "",
    body: "",
    memberId: null,
    date: null,
    pollOptions: "",
    sketch: null,
    pinned: false,
  };
}

/**
 * Filters mailbox items by kind and conditional visibility.
 * kindFilter: "all" | "letter" | "board" | "poll" | "thanks" | "conditional"
 * frontIds: member IDs currently fronting (for conditional messages)
 */
export function filterMessages(
  items: RecordItem[],
  kindFilter: string,
  frontIds: string[],
): RecordItem[] {
  return items.filter((item) => {
    if (!isMessageItem(item)) return false;
    if (kindFilter === "all" && item.kind === "board") return false;
    if (kindFilter !== "all" && item.kind !== kindFilter) return false;
    if (item.kind === "conditional") {
      return item.memberId != null && frontIds.includes(item.memberId);
    }
    return true;
  });
}

/**
 * Splits messages into visible list and a count of hidden conditional messages.
 */
export function splitVisibleMessages(
  items: RecordItem[],
  frontIds: string[],
): { visible: RecordItem[]; hiddenConditionalCount: number } {
  const visible: RecordItem[] = [];
  let hiddenConditionalCount = 0;

  for (const item of items) {
    if (!isMessageItem(item)) continue;
    if (item.kind === "conditional") {
      if (item.memberId != null && frontIds.includes(item.memberId)) {
        visible.push(item);
      } else {
        hiddenConditionalCount++;
      }
    } else {
      visible.push(item);
    }
  }

  return { visible, hiddenConditionalCount };
}

/**
 * Counts visible mailbox items per filter kind.
 */
export function countByFilter(
  items: RecordItem[],
  frontIds: string[],
): Record<string, number> {
  const counts: Record<string, number> = {
    all: 0,
    letter: 0,
    board: 0,
    poll: 0,
    thanks: 0,
    conditional: 0,
  };

  for (const item of items) {
    if (!isMessageItem(item)) continue;
    if (item.kind === "conditional") {
      if (item.memberId != null && frontIds.includes(item.memberId)) {
        counts.all++;
        counts.conditional++;
      }
      continue;
    }
    if (item.kind !== "board") counts.all++;
    counts[item.kind] = (counts[item.kind] ?? 0) + 1;
  }

  return counts;
}

/**
 * Sort order for mailbox:
 * 1. Pinned board notes (pinned: true in extra)
 * 2. Items with date, newest first
 * 3. Undated items, newest updatedAt first
 */
export function sortMessages(items: RecordItem[]): RecordItem[] {
  return [...items].sort((a, b) => {
    if ((a.kind === "board") !== (b.kind === "board"))
      return a.kind === "board" ? -1 : 1;
    const aPinned = a.kind === "board" && a.extra?.pinned === true;
    const bPinned = b.kind === "board" && b.extra?.pinned === true;
    if (aPinned !== bPinned) return aPinned ? -1 : 1;

    const aDate = normalizeIsoDate(a.date);
    const bDate = normalizeIsoDate(b.date);

    if (aDate && bDate) return bDate.localeCompare(aDate);
    if (aDate) return -1;
    if (bDate) return 1;

    return b.updatedAt.localeCompare(a.updatedAt);
  });
}

/**
 * Formats a message date as "DD MMM" (e.g., "12 mar").
 * Returns null for invalid/null dates.
 */
export function formatMessageDate(
  value: string | null,
  language: Language = "pt-BR",
): string | null {
  return formatShortDate(value, language);
}

/** Parses poll options from a multi-line string. Trims, dedupes (case-insensitive), caps at 8. */
export function parsePollOptions(raw: string): string[] {
  const seen = new Set<string>();
  const options: string[] = [];

  for (const line of raw.split("\n")) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    const lower = trimmed.toLowerCase();
    if (seen.has(lower)) continue;
    seen.add(lower);
    options.push(trimmed);
    if (options.length >= 8) break;
  }

  return options;
}

/** Reads poll options from extra, sanitizing to string[]. */
export function readPollOptions(extra: Record<string, unknown>): string[] {
  const raw = extra?.options;
  if (!Array.isArray(raw)) return [];
  return raw
    .map((v) => (typeof v === "string" ? v.trim() : ""))
    .filter((v) => v.length > 0);
}

/** Reads poll votes from extra, sanitizing to Record<string, number> (non-negative ints). */
export function readPollVotes(
  extra: Record<string, unknown>,
): Record<string, number> {
  const raw = extra?.votes;
  if (!raw || typeof raw !== "object") return {};
  const votes: Record<string, number> = {};
  for (const [key, value] of Object.entries(raw)) {
    if (Object.hasOwn(Object.prototype, key) || key === "prototype") continue;
    if (typeof value !== "number" && typeof value !== "string") continue;
    const num = typeof value === "number" ? value : Number(value);
    if (!Number.isFinite(num)) continue;
    const int = Math.floor(num);
    if (int > 0) votes[key] = int;
  }
  return votes;
}

/** Returns a new extra with the vote applied (immutable). Preserves anonymous flag. */
export function applyPollVote(
  extra: Record<string, unknown>,
  option: string,
): Record<string, unknown> {
  const votes = { ...readPollVotes(extra) };
  votes[option] = (votes[option] ?? 0) + 1;
  return {
    ...extra,
    votes,
    anonymous: extra?.anonymous ?? true,
  };
}

/** Total vote count. */
export function pollTotal(votes: Record<string, number>): number {
  let total = 0;
  for (const v of Object.values(votes)) total += v;
  return total;
}

/** An editor may outlive the SWR snapshot that originally opened it. */
export function canEditPoll(
  original: RecordItem,
  current: RecordItem | undefined,
) {
  return (
    current?.kind === "poll" &&
    original.id === current.id &&
    original.updatedAt === current.updatedAt &&
    pollTotal(readPollVotes(current.extra)) === 0
  );
}

/** Integer percentage for an option (0-100). */
export function pollPercent(
  votes: Record<string, number>,
  option: string,
): number {
  const total = pollTotal(votes);
  if (total === 0) return 0;
  return Math.round(((votes[option] ?? 0) / total) * 100);
}

/** Reads sketch data URL from extra, only accepts data:image/... URLs. */
export function readSketch(extra: Record<string, unknown>): string | null {
  const sketch = extra?.sketch;
  if (
    typeof sketch === "string" &&
    /^data:image\/(png|jpeg|webp);base64,[A-Za-z0-9+/=]+$/.test(sketch)
  ) {
    return sketch;
  }
  return null;
}

/** Validates a message draft. Returns array of error messages (empty = valid). */
export function validateMessageDraft(
  draft: MessageDraft,
  language: Language = "pt-BR",
): string[] {
  const tr = panelCopy(language);
  const errors: string[] = [];

  if (!draft.title.trim()) {
    errors.push(tr("messageTitle"));
  }

  const needsBody = ["letter", "thanks", "conditional"].includes(draft.kind);
  if (needsBody && !draft.body.trim()) {
    errors.push(tr("messageError"));
  }

  if (draft.kind === "conditional" && !draft.memberId) {
    errors.push(tr("recipientError"));
  }

  if (draft.kind === "poll") {
    const options = parsePollOptions(draft.pollOptions);
    if (
      options.some(
        (option) =>
          Object.hasOwn(Object.prototype, option) ||
          option === "prototype" ||
          option.length > 120,
      )
    )
      errors.push(tr("optionError"));
    if (options.length < 2) {
      errors.push(tr("pollError"));
    }
  }

  if (draft.date && !isIsoDate(draft.date)) {
    errors.push(tr("dateError"));
  }

  return errors;
}

/** Builds an ItemInput from a validated MessageDraft. */
export function buildMessageInput(draft: MessageDraft): ItemInput {
  const input: ItemInput = {
    kind: draft.kind,
    title: draft.title.trim(),
    body: draft.body.trim(),
    memberId: draft.memberId,
    date: normalizeIsoDate(draft.date),
    extra: {},
  };

  if (draft.kind === "poll") {
    input.extra = {
      options: parsePollOptions(draft.pollOptions),
      votes: {},
      anonymous: true,
    };
  } else if (draft.kind === "board") {
    if (input.extra && draft.pinned) input.extra.pinned = true;
    if (draft.sketch && draft.sketch.startsWith("data:image/")) {
      input.extra = { ...input.extra, sketch: draft.sketch };
    }
  } else if (draft.kind === "conditional") {
    input.extra = { deliverWhenFronting: true };
  }

  return input;
}
