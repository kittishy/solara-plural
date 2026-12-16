import type { Language } from "@/lib/i18n";
import { panelCopy, type PanelKey } from "./WorldsCopy";
import type { CSSProperties } from "react";
import type { PanelProps, RecordItem } from "./types";

export type Member = PanelProps["members"][number];

export type WorldKind =
  | "profile"
  | "memory"
  | "relationship"
  | "garden"
  | "capsule"
  | "space"
  | "year";

export const WORLD_KINDS: readonly WorldKind[] = [
  "profile",
  "memory",
  "relationship",
  "garden",
  "capsule",
  "space",
  "year",
];

export function isWorldKind(value: unknown): value is WorldKind {
  return (
    typeof value === "string" &&
    (WORLD_KINDS as readonly string[]).includes(value)
  );
}

export type WorldTheme = {
  id: string;
  label: PanelKey;
  accent: string;
  soft: string;
  deep: string;
};

export const WORLD_THEMES: readonly WorldTheme[] = [
  {
    id: "lavender",
    label: "lavender",
    accent: "#7c5cbf",
    soft: "#efe8fb",
    deep: "#4c3675",
  },
  {
    id: "ocean",
    label: "sea",
    accent: "#2f7f8f",
    soft: "#e2f2f2",
    deep: "#1f5360",
  },
  {
    id: "forest",
    label: "forest",
    accent: "#4f7a4a",
    soft: "#e8f0e2",
    deep: "#355432",
  },
  {
    id: "sunset",
    label: "sunset",
    accent: "#b5624a",
    soft: "#fbe9e1",
    deep: "#7a3d2d",
  },
  {
    id: "moon",
    label: "moon",
    accent: "#5b6b9e",
    soft: "#e8ebf7",
    deep: "#3a466f",
  },
];

export function themeById(id: unknown): WorldTheme {
  const found =
    typeof id === "string"
      ? WORLD_THEMES.find((theme) => theme.id === id)
      : undefined;
  return found ?? WORLD_THEMES[0];
}

export function themeForItem(item: Pick<RecordItem, "extra">): WorldTheme {
  return themeById(extraString(item.extra, "theme", "lavender"));
}

export type ThemeStyle = CSSProperties & {
  "--theme-accent": string;
  "--theme-soft": string;
  "--theme-deep": string;
};

export function themeStyle(theme: WorldTheme): ThemeStyle {
  return {
    "--theme-accent": theme.accent,
    "--theme-soft": theme.soft,
    "--theme-deep": theme.deep,
  };
}

export function memberAccent(
  member: Pick<Member, "color"> | undefined,
): string {
  return sanitizeHexColor(member?.color) ?? "#8b5cf6";
}

export function extraString(
  extra: Record<string, unknown>,
  key: string,
  fallback = "",
): string {
  const value = extra[key];
  if (typeof value === "string") return value.trim();
  if (typeof value === "number" && Number.isFinite(value)) return String(value);
  return fallback;
}

export function extraStringArray(
  extra: Record<string, unknown>,
  key: string,
): string[] {
  const raw = extra[key];
  const candidates: unknown[] = Array.isArray(raw)
    ? raw
    : typeof raw === "string"
      ? raw.split(/[,;\n]+/)
      : [];
  const seen = new Set<string>();
  const result: string[] = [];
  for (const candidate of candidates) {
    if (typeof candidate !== "string") continue;
    const value = candidate.trim();
    if (!value || seen.has(value)) continue;
    seen.add(value);
    result.push(value);
  }
  return result;
}

export function safeExternalHref(raw: unknown): string | null {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  if (!trimmed) return null;
  try {
    const url = new URL(trimmed);
    if (url.protocol !== "http:" && url.protocol !== "https:") return null;
    if (!url.hostname) return null;
    if (url.username || url.password) return null;
    return url.toString();
  } catch {
    return null;
  }
}

export function linkHostname(href: string): string {
  try {
    return new URL(href).hostname;
  } catch {
    return "";
  }
}

type DateParts = { year: number; month: number; day: number };

function validParts(year: number, month: number, day: number): boolean {
  if (year < 1900 || year > 2100) return false;
  if (month < 1 || month > 12) return false;
  if (day < 1 || day > 31) return false;
  const probe = new Date(Date.UTC(year, month - 1, day));
  return (
    probe.getUTCFullYear() === year &&
    probe.getUTCMonth() === month - 1 &&
    probe.getUTCDate() === day
  );
}

function parseDateParts(value: unknown): DateParts | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (!trimmed) return null;
  const iso = /^(\d{4})-(\d{2})-(\d{2})(?:[T\s]|$)/.exec(trimmed);
  if (iso) {
    const year = Number(iso[1]);
    const month = Number(iso[2]);
    const day = Number(iso[3]);
    return validParts(year, month, day) ? { year, month, day } : null;
  }
  const parsed = new Date(trimmed);
  if (Number.isNaN(parsed.getTime())) return null;
  const parts = {
    year: parsed.getUTCFullYear(),
    month: parsed.getUTCMonth() + 1,
    day: parsed.getUTCDate(),
  };
  return validParts(parts.year, parts.month, parts.day) ? parts : null;
}

export function formatDateBr(value: unknown): string | null {
  const parts = parseDateParts(value);
  if (!parts) return null;
  const day = String(parts.day).padStart(2, "0");
  const month = String(parts.month).padStart(2, "0");
  return `${day}/${month}/${parts.year}`;
}

export function formatDateLong(
  value: unknown,
  language: Language = "pt-BR",
): string | null {
  const parts = parseDateParts(value);
  if (!parts) return null;
  return new Intl.DateTimeFormat(language, {
    dateStyle: "long",
    timeZone: "UTC",
  }).format(Date.UTC(parts.year, parts.month - 1, parts.day));
}

export function dateInputValue(value: unknown): string {
  const parts = parseDateParts(value);
  if (!parts) return "";
  return `${parts.year}-${String(parts.month).padStart(2, "0")}-${String(parts.day).padStart(2, "0")}`;
}

export type HistoryEntry = { when: string; title: string; body: string };

function readRecordString(
  record: Record<string, unknown>,
  key: string,
): string {
  const value = record[key];
  return typeof value === "string" ? value.trim() : "";
}

export function parseHistory(value: unknown): HistoryEntry[] {
  const lines: unknown[] = Array.isArray(value)
    ? value
    : typeof value === "string"
      ? value.split(/\r?\n/)
      : [];
  const entries: HistoryEntry[] = [];
  for (const line of lines) {
    if (typeof line === "string") {
      const trimmed = line.trim();
      if (!trimmed) continue;
      const parts = trimmed.split("|").map((part) => part.trim());
      if (parts.length === 1) {
        entries.push({ when: "", title: parts[0], body: "" });
      } else {
        const when = parts[0];
        const title = parts[1] ?? "";
        const body = parts.slice(2).join(" | ").trim();
        if (!title) continue;
        entries.push({ when, title, body });
      }
      continue;
    }
    if (typeof line === "object" && line !== null && !Array.isArray(line)) {
      const record = line as Record<string, unknown>;
      const title = readRecordString(record, "title");
      if (!title) continue;
      entries.push({
        when: readRecordString(record, "when"),
        title,
        body: readRecordString(record, "body"),
      });
    }
  }
  return entries;
}

export function serializeHistory(entries: readonly HistoryEntry[]): string {
  return entries
    .filter((entry) => entry.title.trim())
    .map((entry) => {
      const when = entry.when.trim();
      const title = entry.title.trim();
      const body = entry.body.trim();
      if (when)
        return body ? `${when} | ${title} | ${body}` : `${when} | ${title}`;
      return body ? ` | ${title} | ${body}` : title;
    })
    .join("\n");
}

export function capsuleRevealAt(item: RecordItem): number | null {
  const raw = extraString(item.extra, "revealAt") || (item.date ?? "");
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const parts = parseDateParts(trimmed);
  if (parts) return Date.UTC(parts.year, parts.month - 1, parts.day);
  const parsed = Date.parse(trimmed);
  return Number.isNaN(parsed) ? null : parsed;
}

export type CapsuleState = "ready" | "sealed" | "undated";

export function capsuleState(item: RecordItem, now: number): CapsuleState {
  const revealAt = capsuleRevealAt(item);
  if (revealAt === null) return "undated";
  return now >= revealAt ? "ready" : "sealed";
}

export function memberById(
  members: readonly Member[],
  id: string | null | undefined,
): Member | undefined {
  if (!id) return undefined;
  return members.find((member) => member.id === id);
}

export function memberName(
  members: readonly Member[],
  id: string | null | undefined,
  language: Language = "pt-BR",
): string {
  return memberById(members, id)?.name ?? panelCopy(language)("someone");
}

export function orderMembersByFront(
  members: readonly Member[],
  frontIds: readonly string[],
): Member[] {
  const front = new Set(frontIds);
  const first: Member[] = [];
  const rest: Member[] = [];
  for (const member of members) {
    if (front.has(member.id)) first.push(member);
    else rest.push(member);
  }
  return [...first, ...rest];
}

export function sanitizeHexColor(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const match = /^#?([0-9a-f]{6})$/i.exec(value.trim());
  return match ? `#${match[1].toLowerCase()}` : null;
}

function hashString(value: string): number {
  let hash = 2166136261;
  for (let index = 0; index < value.length; index += 1) {
    hash ^= value.charCodeAt(index);
    hash = Math.imul(hash, 16777619);
  }
  return hash >>> 0;
}

const NODE_COLORS = [
  "#8b5cf6",
  "#e8759b",
  "#5b9bd5",
  "#6fa878",
  "#e0a458",
  "#9a7bc4",
];

export type ConstellationNode = {
  id: string;
  name: string;
  color: string;
  x: number;
  y: number;
  fronting: boolean;
};

export type ConstellationEdge = {
  id: string;
  label: string;
  memberIds: string[];
  points: { x: number; y: number }[];
};

export type ConstellationMap = {
  nodes: ConstellationNode[];
  edges: ConstellationEdge[];
};

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

export function buildConstellation(
  members: readonly Member[],
  relationships: readonly RecordItem[],
  frontIds: readonly string[],
  width = 320,
  height = 250,
): ConstellationMap {
  const centerX = width / 2;
  const centerY = height / 2;
  const front = new Set(frontIds);
  const nodes: ConstellationNode[] = members.map((member, index) => {
    let x = centerX;
    let y = centerY;
    if (members.length > 1) {
      const angle = -Math.PI / 2 + (index * Math.PI * 2) / members.length;
      x = centerX + Math.cos(angle) * width * 0.36;
      y = centerY + Math.sin(angle) * height * 0.34;
      const jitterX = (hashString(member.id) % 9) - 4;
      const jitterY = (Math.floor(hashString(`${member.id}:y`)) % 9) - 4;
      x = clamp(x + jitterX, 20, width - 20);
      y = clamp(y + jitterY, 20, height - 20);
    }
    return {
      id: member.id,
      name: member.name,
      color:
        sanitizeHexColor(member.color) ??
        NODE_COLORS[index % NODE_COLORS.length],
      x,
      y,
      fronting: front.has(member.id),
    };
  });

  const byId = new Map(nodes.map((node) => [node.id, node]));
  const edges: ConstellationEdge[] = [];
  for (const relationship of relationships) {
    if (relationship.kind !== "relationship") continue;
    const ids = Array.from(
      new Set(extraStringArray(relationship.extra, "members")),
    ).filter((id) => byId.has(id));
    if (ids.length < 2) continue;
    edges.push({
      id: relationship.id,
      label: relationship.title,
      memberIds: ids,
      points: ids.map((id) => {
        const node = byId.get(id) as ConstellationNode;
        return { x: node.x, y: node.y };
      }),
    });
  }

  return { nodes, edges };
}

export type FlowerKind =
  | "daisy"
  | "tulip"
  | "sunflower"
  | "lavender"
  | "rose"
  | "sprout";

export const FLOWER_KINDS: readonly { id: FlowerKind; label: PanelKey }[] = [
  { id: "daisy", label: "daisy" },
  { id: "tulip", label: "tulip" },
  { id: "sunflower", label: "sunflower" },
  { id: "lavender", label: "lavender" },
  { id: "rose", label: "rose" },
  { id: "sprout", label: "sprout" },
];

export type FlowerColor = { id: string; label: PanelKey; value: string };

export const FLOWER_COLORS: readonly FlowerColor[] = [
  { id: "rose", label: "rose", value: "#e8759b" },
  { id: "sun", label: "yellow", value: "#f2b544" },
  { id: "lilac", label: "lilac", value: "#a98bd6" },
  { id: "coral", label: "coral", value: "#e2836a" },
  { id: "sky", label: "sky", value: "#7fb3d5" },
  { id: "mint", label: "mint", value: "#7fbf9a" },
  { id: "cream", label: "cream", value: "#f0dcc0" },
];

const DEFAULT_FLOWER_COLOR = "#e8759b";

export function flowerKind(value: unknown): FlowerKind {
  return typeof value === "string" &&
    FLOWER_KINDS.some((kind) => kind.id === value)
    ? (value as FlowerKind)
    : "daisy";
}

export function flowerColor(value: unknown): string {
  if (typeof value === "string") {
    const named = FLOWER_COLORS.find((color) => color.id === value);
    if (named) return named.value;
    const hex = sanitizeHexColor(value);
    if (hex) return hex;
  }
  return DEFAULT_FLOWER_COLOR;
}

export type PlantSpot = {
  id: string;
  x: number;
  y: number;
  scale: number;
  tilt: number;
  z: number;
};

export function plantLayout(items: readonly RecordItem[]): PlantSpot[] {
  return items.map((item, index) => {
    const hash = hashString(item.id);
    const x = 8 + ((hash + index * 37) % 85);
    const y = 38 + ((Math.floor(hash / 7) + index * 23) % 50);
    const scale = 0.85 + ((hash >>> 3) % 31) / 100;
    const tilt = ((hash >>> 5) % 17) - 8;
    return { id: item.id, x, y, scale, tilt, z: index };
  });
}

export function getItemYear(item: RecordItem): number | null {
  if (item.kind === "year") {
    const raw = item.extra.year;
    if (
      typeof raw === "number" &&
      Number.isInteger(raw) &&
      raw >= 1900 &&
      raw <= 2100
    ) {
      return raw;
    }
    if (typeof raw === "string" && /^\d{4}$/.test(raw.trim())) {
      const parsed = Number(raw.trim());
      return parsed >= 1900 && parsed <= 2100 ? parsed : null;
    }
    return null;
  }
  const raw = item.date ?? item.createdAt;
  const match = /^(\d{4})-/.exec(typeof raw === "string" ? raw.trim() : "");
  if (!match) return null;
  const year = Number(match[1]);
  return year >= 1900 && year <= 2100 ? year : null;
}

export function availableYears(
  items: readonly RecordItem[],
  currentYear: number,
): number[] {
  const years = new Set<number>([currentYear]);
  for (const item of items) {
    const year = getItemYear(item);
    if (year !== null) years.add(year);
  }
  return Array.from(years).sort((a, b) => b - a);
}

export type YearMoment = { id: string; title: string; kind: WorldKind };

export type YearSummary = {
  year: number;
  total: number;
  counts: Record<WorldKind, number>;
  highlights: string[];
  moments: YearMoment[];
};

function itemTime(item: RecordItem): number {
  const raw = item.date ?? item.createdAt;
  const parsed = typeof raw === "string" ? Date.parse(raw) : Number.NaN;
  return Number.isNaN(parsed) ? 0 : parsed;
}

export function sortItemsByDateDesc(
  items: readonly RecordItem[],
): RecordItem[] {
  return [...items].sort((a, b) => itemTime(b) - itemTime(a));
}

export function sortItemsByCreatedAsc(
  items: readonly RecordItem[],
): RecordItem[] {
  return [...items].sort((a, b) => itemTime(a) - itemTime(b));
}

export function buildYearSummary(
  items: readonly RecordItem[],
  year: number,
): YearSummary {
  const counts = Object.fromEntries(
    WORLD_KINDS.map((kind) => [kind, 0]),
  ) as Record<WorldKind, number>;
  const highlights: string[] = [];
  const seenHighlights = new Set<string>();
  const moments: YearMoment[] = [];

  for (const item of sortItemsByCreatedAsc(items)) {
    if (getItemYear(item) !== year) continue;
    if (!isWorldKind(item.kind)) continue;
    counts[item.kind] += 1;
    moments.push({ id: item.id, title: item.title, kind: item.kind });
    if (item.kind === "year") {
      for (const highlight of extraStringArray(item.extra, "highlights")) {
        if (seenHighlights.has(highlight)) continue;
        seenHighlights.add(highlight);
        highlights.push(highlight);
      }
    }
  }

  return {
    year,
    total: WORLD_KINDS.reduce((sum, kind) => sum + counts[kind], 0),
    counts,
    highlights,
    moments,
  };
}

export const KIND_LABELS: Record<WorldKind, PanelKey> = {
  profile: "profile",
  memory: "memory",
  relationship: "bond",
  garden: "flower",
  capsule: "capsule",
  space: "space",
  year: "yearEntry",
};
