import type { PanelMember, RecordItem } from "./types";

export type Energy = "low" | "medium" | "high";

export const ENERGY_OPTIONS: ReadonlyArray<{
  value: Energy;
  label: string;
  hint: string;
}> = [
  { value: "low", label: "Baixa", hint: "Pouca energia" },
  { value: "medium", label: "Média", hint: "No ritmo" },
  { value: "high", label: "Alta", hint: "Com gás" },
];

export const MOOD_OPTIONS: ReadonlyArray<{ value: string; label: string }> = [
  { value: "calmo", label: "Calmo" },
  { value: "bem", label: "Bem" },
  { value: "cansado", label: "Cansado" },
  { value: "ansioso", label: "Ansioso" },
  { value: "triste", label: "Triste" },
  { value: "sensivel", label: "Sensível" },
];

const ENERGY_LABEL: Record<Energy, string> = {
  low: "baixa",
  medium: "média",
  high: "alta",
};

const TIMELINE_KINDS = new Set(["note", "task", "event", "context", "front", "diary", "handoff", "aware", "uncertain"]);

const TIMELINE_KIND_LABEL: Record<string, string> = {
  front: "Frente",
  note: "Nota",
  context: "Contexto", diary: "Diário", handoff: "Passagem", aware: "Co-consciência", uncertain: "Frente incerta",
  task: "Tarefa",
  event: "Evento",
};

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
): string[] {
  const byId = new Map(members.map((member) => [member.id, member.name]));
  return frontIds.map((id) => byId.get(id) ?? "Alguém do sistema");
}

function joinNames(names: string[]): string {
  if (names.length <= 1) return names[0] ?? "";
  return `${names.slice(0, -1).join(", ")} e ${names[names.length - 1]}`;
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
): TimelineEntry[] {
  const todayKey = formatLocalDayKey(now);
  const entries: TimelineEntry[] = [];

  if (frontIds.length > 0) {
    const names = memberNames(frontIds, members);
    entries.push({
      id: `front:${frontIds.join("+")}`,
      kind: "front",
      kindLabel: TIMELINE_KIND_LABEL.front,
      label: `Frente atual · ${joinNames(names)}`,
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
    const kind = item.kind;
    const time =
      timelineTime(item) > 0
        ? new Date(timelineTime(item)).toLocaleTimeString("pt-BR", {
            hour: "2-digit",
            minute: "2-digit",
          })
        : null;
    entries.push({
      id: item.id,
      kind,
      kindLabel: TIMELINE_KIND_LABEL[kind] ?? "Item",
      label: item.title || "Sem título",
      detail: item.body.trim() || undefined,
      time,
      memberId: item.memberId,
      done: item.extra.status === "done" || item.extra.done === true,
    });
  }

  return entries;
}

function moodLabel(value: string): string {
  const match = MOOD_OPTIONS.find(
    (option) => option.value === value.toLowerCase(),
  );
  if (match) return match.label;
  return value.charAt(0).toUpperCase() + value.slice(1);
}

function formatLongDate(date: Date): string {
  const formatted = new Intl.DateTimeFormat("pt-BR", {
    weekday: "long",
    day: "numeric",
    month: "long",
  }).format(date);
  return formatted.charAt(0).toUpperCase() + formatted.slice(1);
}

function formatShortDate(item: RecordItem): string {
  const key = effectiveDayKey(item);
  if (!key) return "";
  const [year, month, day] = key.split("-").map(Number);
  if (!year || !month || !day) return key;
  return new Intl.DateTimeFormat("pt-BR", {
    day: "numeric",
    month: "short",
  }).format(new Date(year, month - 1, day));
}

function messageFromError(error: unknown): string {
  if (error instanceof Error && error.message.trim()) return error.message;
  return "Não foi possível salvar agora. Tente de novo em instantes.";
}

function frontMessage(
  names: string[],
  checkin: CheckinValue | null,
  preferences: PreferencesValue,
): string {
  const parts: string[] = [];
  if (names.length > 1) {
    parts.push(
      `Vocês estão na frente agora.`,
    );
  } else if (names.length === 1) {
    parts.push(`Aqui está o que ficou para hoje.`);
  } else {
    parts.push(
      "Ninguém está marcado na frente agora. Se a frente estiver incerta, tudo bem registrar isso.",
    );
  }

  if (checkin?.energy === "low") {
    parts.push("Uma coisa de cada vez.");
  } else if (checkin?.energy === "high") {
    parts.push("Escolha por onde começar.");
  }

  if (preferences.noPressure) parts.push("Sem pressão hoje. Só o que couber.");
  if (preferences.lowStim) {
    parts.push("Modo de baixo estímulo ativo.");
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

export { ENERGY_LABEL, effectiveDayKey, formatLongDate, formatShortDate, frontMessage, joinNames, messageFromError, moodLabel, sortedByRecency };
