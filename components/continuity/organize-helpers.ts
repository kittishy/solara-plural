import type { Language } from "@/lib/i18n";
import { panelCopy } from "./WorldsCopy";
import {
  dayLabel,
  formatShortDate,
  isIsoDate,
  normalizeIsoDate,
  todayIso,
} from "./continuity-format";
import type { ItemInput, RecordItem } from "./types";
import { safeExternalHref, extraString } from "./Worlds.helpers";

export const organizeLabels = {
  event: "schedule",
  task: "tasks",
  agreement: "agreements",
  inventory: "inventory",
  wish: "wishes",
  library: "library",
  diary: "diary",
} as const;
export type OrganizeKind = keyof typeof organizeLabels;
type Extra = RecordItem["extra"];
export const isOrganizeItem = (item: RecordItem) =>
  Object.hasOwn(organizeLabels, item.kind);
export const readSafeUrl = safeExternalHref;
export const readUrl = (extra: Extra) => readSafeUrl(extra.url);
export const isOverdue = (date: string | null, today: string) =>
  !!date && isIsoDate(date) && date < today;
export const sortAgenda = (items: RecordItem[]) =>
  [...items].sort(
    (a, b) =>
      (a.date || "z").localeCompare(b.date || "z") ||
      extraString(a.extra, "time").localeCompare(extraString(b.extra, "time")),
  );
export const sortDiary = (items: RecordItem[]) =>
  [...items].sort(
    (a, b) =>
      (b.date || "").localeCompare(a.date || "") ||
      b.createdAt.localeCompare(a.createdAt),
  );

function grouped(items: RecordItem[], key: (item: RecordItem) => string) {
  const groups = new Map<string, RecordItem[]>();
  for (const item of items) {
    const k = key(item);
    if (!groups.has(k)) groups.set(k, []);
    groups.get(k)?.push(item);
  }
  return Array.from(groups.entries());
}
export const groupAgenda = (
  items: RecordItem[],
  today: string,
  language: Language = "pt-BR",
) =>
  grouped(sortAgenda(items), (item) => item.date || "").map(
    ([date, items]) => ({
      date,
      label: date
        ? dayLabel(date, today, language)
        : panelCopy(language)("undated"),
      items,
    }),
  );

export const statuses = ["todo", "doing", "done"] as const;
type TaskStatus = (typeof statuses)[number];
export const readTaskStatus = ({
  extra: { status },
}: RecordItem): TaskStatus =>
  status === "doing" || status === "done" ? status : "todo";
export const taskStatusLabel = (s: TaskStatus, language: Language = "pt-BR") =>
  panelCopy(language)(s === "done" ? "completed" : s);
export const moveTaskStatus = (s: TaskStatus, direction: 1 | -1) =>
  statuses[statuses.indexOf(s) + direction] ?? null;
export const nextTaskStatus = (s: TaskStatus) => moveTaskStatus(s, 1) ?? "todo";
export function groupTasks(items: RecordItem[]) {
  const groups: Record<TaskStatus, RecordItem[]> = {
    todo: [],
    doing: [],
    done: [],
  };
  for (const item of [...items].sort((a, b) =>
    b.updatedAt.localeCompare(a.updatedAt),
  ))
    groups[readTaskStatus(item)].push(item);
  return groups;
}
export const readLocation = (extra: Extra) => extraString(extra, "location");
export const readQuantity = ({ quantity }: Extra) =>
  typeof quantity === "number" && Number.isFinite(quantity) && quantity >= 0
    ? Math.floor(quantity)
    : 1;
export const adjustQuantity = (extra: Extra, delta: number): Extra => ({
  ...extra,
  quantity: Math.max(0, readQuantity(extra) + delta),
});
export const groupInventory = (
  items: RecordItem[],
  language: Language = "pt-BR",
) =>
  grouped(items, (item) => readLocation(item.extra))
    .sort(([a], [b]) => Number(!a) - Number(!b) || a.localeCompare(b, language))
    .map(([location, items]) => ({
      location: location || panelCopy(language)("noLocation"),
      items,
    }));
export const books = {
  quero: "toRead",
  lendo: "readingNow",
  lido: "read",
} as const;
export const readBookStatus = ({ status }: Extra): keyof typeof books =>
  status === "lendo" || status === "lido" ? status : "quero";
export const nextBookStatus = (s: keyof typeof books) =>
  (({ quero: "lendo", lendo: "lido", lido: "quero" }) as const)[s];
export const priorities = {
  alta: "high",
  media: "medium",
  baixa: "low",
} as const;
export const readWishPriority = ({
  priority,
}: Extra): keyof typeof priorities =>
  priority === "baixa" || priority === "alta" ? priority : "media";
export const isWishDone = (extra: Extra) => extra.done === true;
export const toggleWishDone = (extra: Extra) => ({
  ...extra,
  done: !isWishDone(extra),
});
export const sortWishes = (items: RecordItem[]) => {
  const rank = (item: RecordItem) =>
    Number(isWishDone(item.extra)) * 3 +
    Object.keys(priorities).indexOf(readWishPriority(item.extra));
  return [...items].sort((a, b) => rank(a) - rank(b));
};

export function emptyOrganizeDraft(
  kind: OrganizeKind,
  today = todayIso(),
  item?: RecordItem,
) {
  const extra = item?.extra ?? {};
  return {
    title:
      item?.kind === "diary" && item.extra.autoDiaryTitle === true
        ? ""
        : (item?.title ?? ""),
    body: item?.body ?? "",
    memberId: item?.memberId ?? (null as string | null),
    date: item?.date ?? (kind === "event" || kind === "diary" ? today : ""),
    time: extraString(extra, "time"),
    location: readLocation(extra),
    unit: extraString(extra, "unit"),
    quantity: readQuantity(extra),
    url: readUrl(extra) ?? "",
    priority: readWishPriority(extra),
    done: isWishDone(extra),
    author: extraString(extra, "author"),
    bookStatus: readBookStatus(extra),
    status: item ? readTaskStatus(item) : statuses[0],
  };
}
export type OrganizeDraft = ReturnType<typeof emptyOrganizeDraft>;
export function validateOrganizeDraft(
  kind: OrganizeKind,
  d: OrganizeDraft,
  language: Language = "pt-BR",
) {
  const tr = panelCopy(language);
  const errors: string[] = [];
  if (kind !== "diary" && !d.title.trim()) errors.push(tr("nameError"));
  if (kind === "event" && !d.date) errors.push(tr("eventError"));
  if (d.date && !isIsoDate(d.date)) errors.push(tr("dateError"));
  if (d.time && !/^([01]\d|2[0-3]):[0-5]\d$/.test(d.time))
    errors.push(tr("timeError"));
  if (kind === "diary" && !d.body.trim()) errors.push(tr("diaryError"));
  if (kind === "agreement" && !d.body.trim()) errors.push(tr("agreementError"));
  if (kind === "inventory") {
    if (!d.location.trim()) errors.push(tr("locationError"));
    if (!Number.isSafeInteger(d.quantity) || d.quantity < 0)
      errors.push(tr("quantityError"));
  }
  if (d.url.trim() && !readSafeUrl(d.url)) errors.push(tr("urlError"));
  return errors;
}
export function buildOrganizeInput(
  kind: OrganizeKind,
  d: OrganizeDraft,
  language: Language = "pt-BR",
): ItemInput {
  const tr = panelCopy(language);
  const date = normalizeIsoDate(d.date);
  const extra = {
    event: { responsibleId: d.memberId, time: d.time },
    task: { status: d.status },
    agreement: {},
    diary: d.title.trim() ? {} : { autoDiaryTitle: true },
    inventory: {
      location: d.location.trim(),
      quantity: Math.floor(d.quantity),
      unit: d.unit.trim(),
    },
    wish: { url: readSafeUrl(d.url), priority: d.priority, done: d.done },
    library: {
      author: d.author.trim(),
      status: d.bookStatus,
      url: readSafeUrl(d.url),
    },
  }[kind];
  return {
    kind,
    title:
      d.title.trim() ||
      (date
        ? tr("diaryFor") + " " + formatShortDate(date, language)
        : tr("diary")),
    body: d.body.trim(),
    memberId: d.memberId,
    date,
    extra,
  };
}

export function localizedTime(time: string, language: Language) {
  if (!/^([01]\d|2[0-3]):[0-5]\d$/.test(time)) return time;
  return new Intl.DateTimeFormat(language, {
    hour: "numeric",
    minute: "2-digit",
    timeZone: "UTC",
  }).format(new Date("2000-01-01T" + time + "Z"));
}
