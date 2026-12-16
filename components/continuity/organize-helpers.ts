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
  event: "Agenda",
  task: "Tarefas",
  agreement: "Acordos",
  inventory: "Inventário",
  wish: "Desejos",
  library: "Biblioteca",
  diary: "Diário",
};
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
export const groupAgenda = (items: RecordItem[], today: string) =>
  grouped(sortAgenda(items), (item) => item.date || "").map(
    ([date, items]) => ({
      date,
      label: date ? dayLabel(date, today) : "Sem data",
      items,
    }),
  );

export const statuses = ["todo", "doing", "done"] as const;
type TaskStatus = (typeof statuses)[number];
export const readTaskStatus = ({
  extra: { status },
}: RecordItem): TaskStatus =>
  status === "doing" || status === "done" ? status : "todo";
export const taskStatusLabel = (s: TaskStatus) =>
  ({ todo: "A fazer", doing: "Fazendo", done: "Concluídas" })[s];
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
export const groupInventory = (items: RecordItem[]) =>
  grouped(items, (item) => readLocation(item.extra))
    .sort(([a], [b]) => Number(!a) - Number(!b) || a.localeCompare(b, "pt-BR"))
    .map(([location, items]) => ({ location: location || "Sem local", items }));
export const books = { quero: "Quero ler", lendo: "Lendo", lido: "Já li" };
export const readBookStatus = ({ status }: Extra): keyof typeof books =>
  status === "lendo" || status === "lido" ? status : "quero";
export const nextBookStatus = (s: keyof typeof books) =>
  (({ quero: "lendo", lendo: "lido", lido: "quero" }) as const)[s];
export const priorities = { alta: "Alta", media: "Média", baixa: "Baixa" };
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
    title: item?.title ?? "",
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
export function validateOrganizeDraft(kind: OrganizeKind, d: OrganizeDraft) {
  const errors: string[] = [];
  if (kind !== "diary" && !d.title.trim())
    errors.push("Dê um nome para este item.");
  if (kind === "event" && !d.date)
    errors.push("Escolha uma data para o evento.");
  if (d.date && !isIsoDate(d.date))
    errors.push("Use uma data válida (AAAA-MM-DD).");
  if (d.time && !/^([01]\d|2[0-3]):[0-5]\d$/.test(d.time))
    errors.push("Use um horário válido (HH:MM).");
  if (kind === "diary" && !d.body.trim())
    errors.push("Escreva no diário antes de salvar.");
  if (kind === "agreement" && !d.body.trim())
    errors.push("Escreva o combinado antes de salvar.");
  if (kind === "inventory") {
    if (!d.location.trim()) errors.push("Informe onde o item fica guardado.");
    if (!Number.isSafeInteger(d.quantity) || d.quantity < 0)
      errors.push(
        "A quantidade precisa ser um número inteiro maior ou igual a zero.",
      );
  }
  if (d.url.trim() && !readSafeUrl(d.url))
    errors.push("Use um link http:// ou https://.");
  return errors;
}
export function buildOrganizeInput(
  kind: OrganizeKind,
  d: OrganizeDraft,
): ItemInput {
  const date = normalizeIsoDate(d.date);
  const extra = {
    event: { responsibleId: d.memberId, time: d.time },
    task: { status: d.status },
    agreement: {},
    diary: {},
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
      (date ? "Diário de " + formatShortDate(date) : "Diário"),
    body: d.body.trim(),
    memberId: d.memberId,
    date,
    extra,
  };
}
