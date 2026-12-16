import type { Language } from "@/lib/i18n";
import { todayCopy, displayTitle } from "./today-i18n";
import type { PanelMember, RecordItem } from "./types";

export type Energy = "low" | "medium" | "high";

export const ENERGY_OPTIONS = ["low","medium","high"] as const;
export const MOOD_OPTIONS = ["calmo","bem","cansado","ansioso","triste","sensivel"] as const;

const timelineKinds = ["note", "task", "event", "context", "front", "diary", "handoff", "aware", "uncertain"] as const;
const TIMELINE_KINDS = new Set<string>(timelineKinds);

export type TimelineEntry = {
  id: string;
  kind: string;
  kindLabel: string;
  label: string;
  detail?: string;
  time: string | null;
  memberId?: string | null;
  done?: boolean;
};

export type CheckinValue = {
  energy: Energy;
  mood: string | null;
};

export type PreferencesValue = {
  lowStim: boolean;
  noPressure: boolean;
  item: RecordItem | null;
};

/** Local calendar day key (YYYY-MM-DD), never UTC-shifted. */
export function formatLocalDayKey(value: string | Date): string {
  if (typeof value === "string") {
    const trimmed = value.trim();
    if (/^\d{4}-\d{2}-\d{2}$/.test(trimmed)) return trimmed;
    if (!trimmed) return "";
    const parsed = new Date(trimmed);
    if (Number.isNaN(parsed.getTime())) return "";
    return toLocalKey(parsed);
  }
  if (Number.isNaN(value.getTime())) return "";
  return toLocalKey(value);
}

function toLocalKey(date: Date): string {
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}

function timeValue(value: string | null | undefined): number {
  if (!value) return 0;
  const parsed = Date.parse(value);
  return Number.isNaN(parsed) ? 0 : parsed;
}

function itemSortValue(item: RecordItem): number {
  return timeValue(item.updatedAt) || timeValue(item.createdAt);
}

export function latestOfKind(
  items: RecordItem[],
  kind: string,
): RecordItem | null {
  let latest: RecordItem | null = null;
  let latestValue = -Infinity;
  for (const item of items) {
    if (item.kind !== kind) continue;
    const value = itemSortValue(item);
    if (latest === null || value > latestValue) {
      latest = item;
      latestValue = value;
    }
  }
  return latest;
}

export function parsePreferences(items: RecordItem[]): PreferencesValue {
  const item = latestOfKind(items, "preferences");
  const extra = item?.extra ?? {};
  return {
    lowStim: extra.lowStim === true,
    noPressure: extra.noPressure === true,
    item,
  };
}

export function parseCheckin(
  item: RecordItem | null | undefined,
): CheckinValue | null {
  if (!item || item.kind !== "checkin") return null;
  const energy = item.extra.energy;
  if (energy !== "low" && energy !== "medium" && energy !== "high") return null;
  const mood =
    typeof item.extra.mood === "string" && item.extra.mood.trim()
      ? item.extra.mood.trim()
      : null;
  return { energy, mood };
}

function effectiveDayKey(item: RecordItem): string {
  if (item.date) {
    const key = formatLocalDayKey(item.date);
    if (key) return key;
  }
  return formatLocalDayKey(item.createdAt);
}

export function memberNames(
  frontIds: string[],
  members: PanelMember[],
  language: Language = "pt-BR",
): string[] {
  const c = todayCopy[language];
  const byId = new Map(members.map((member) => [member.id, member.name]));
  return frontIds.map((id) => byId.get(id) ?? c.anonymousMember);
}

function joinNames(names: string[], language: Language): string {
  return new Intl.ListFormat(language).format(names);
}

function timelineTime(item: RecordItem): number {
  const hour = item.extra.time;
  if (item.date && typeof hour === "string" && /^([01]\d|2[0-3]):[0-5]\d$/.test(hour)) {
    return timeValue(formatLocalDayKey(item.date) + "T" + hour);
  }
  return timeValue(item.createdAt);
}

export function buildTimeline(
  items: RecordItem[],
  frontIds: string[],
  members: PanelMember[],
  now: Date,
  language: Language = "pt-BR",
): TimelineEntry[] {
  const c = todayCopy[language];
  const todayKey = formatLocalDayKey(now);
  const entries: TimelineEntry[] = [];

  if (frontIds.length > 0) {
    const names = memberNames(frontIds, members, language);
    entries.push({
      id: `front:${frontIds.join("+")}`,
      kind: "front",
      kindLabel: c.front,
      label: `${c.currentFront} · ${joinNames(names, language)}`,
      time: null,
    });
  }

  const todayItems = items
    .filter(
      (item) =>
        TIMELINE_KINDS.has(item.kind) && effectiveDayKey(item) === todayKey,
    )
    .sort(
      (a, b) =>
        timelineTime(a) - timelineTime(b) || a.id.localeCompare(b.id),
    );

  for (const item of todayItems) {
    const kind = item.kind as typeof timelineKinds[number];
    const time =
      timelineTime(item) > 0
        ? new Date(timelineTime(item)).toLocaleTimeString(language, {
            hour: "2-digit",
            minute: "2-digit",
          })
        : null;
    entries.push({
      id: item.id,
      kind,
      kindLabel: c[kind],
      label: displayTitle(item, language) || c.untitled,
      detail: item.body.trim() || undefined,
      time,
      memberId: item.memberId,
      done: item.extra.status === "done" || item.extra.done === true,
    });
  }

  return entries;
}

function moodLabel(value: string, language: Language): string {
  const key = MOOD_OPTIONS.find(mood => mood === value);
  return key ? todayCopy[language][key] : value;
}

function formatLongDate(date: Date, language: Language): string {
  const formatted = new Intl.DateTimeFormat(language, {
    weekday: "long",
    day: "numeric",
    month: "long",
  }).format(date);
  return formatted.charAt(0).toUpperCase() + formatted.slice(1);
}

function formatShortDate(item: RecordItem, language: Language): string {
  const key = effectiveDayKey(item);
  if (!key) return "";
  const [year, month, day] = key.split("-").map(Number);
  if (!year || !month || !day) return key;
  return new Intl.DateTimeFormat(language, {
    day: "numeric",
    month: "short",
  }).format(new Date(year, month - 1, day));
}

function messageFromError(error: unknown, language: Language): string {
  const c = todayCopy[language];
  if (error instanceof Error && error.message.trim()) return error.message;
  return c.genericError;
}

function frontMessage(
  names: string[],
  checkin: CheckinValue | null,
  preferences: PreferencesValue,
  language: Language,
): string {
  const c = todayCopy[language];
  const parts: string[] = [];
  if (names.length > 1) {
    parts.push(
      c.severalFront,
    );
  } else if (names.length === 1) {
    parts.push(c.singleFront);
  } else {
    parts.push(
      c.emptyFront,
    );
  }

  if (checkin?.energy === "low") {
    parts.push(c.oneThing);
  } else if (checkin?.energy === "high") {
    parts.push(c.choose);
  }

  if (preferences.noPressure) parts.push(c.noPressureToday);
  if (preferences.lowStim) {
    parts.push(c.lowActiveAlt);
  }
  return parts.join(" ");
}

function sortedByRecency(items: RecordItem[]): RecordItem[] {
  return [...items].sort((a, b) => {
    const byCreated = timeValue(b.createdAt) - timeValue(a.createdAt);
    if (byCreated !== 0) return byCreated;
    return timeValue(b.updatedAt) - timeValue(a.updatedAt);
  });
}

export { effectiveDayKey, formatLongDate, formatShortDate, frontMessage, joinNames, messageFromError, moodLabel, sortedByRecency };
