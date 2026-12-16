/**
 * CareLogic — pure helpers behind the Care section.
 *
 * Kept framework-free on purpose: the panel components stay thin and every
 * decision here is unit-tested. Items are typed structurally so this module
 * does not depend on the shared `./types` module (owned elsewhere).
 */

export const CARE_KINDS = ["comfort", "phrase", "orientation", "sensory"] as const;

export type CareKind = (typeof CARE_KINDS)[number];

export const CARE_KIND_LABELS: Record<CareKind, string> = {
  comfort: "Conforto",
  phrase: "Frases",
  orientation: "Orientação",
  sensory: "Sensorial",
};

/** Sensory toggles offered as suggestions. Free text is still allowed. */
export const SENSORY_TAGS = [
  "Luz baixa",
  "Som baixo",
  "Toque leve",
  "Sem pressa",
  "Espaço silencioso",
  "Sem telas brilhantes",
] as const;

/** Minimal shape this module needs from a continuity record. */
export interface CareItem {
  id: string;
  kind: string;
  title: string;
  body: string;
  extra: Record<string, unknown>;
}

export interface SettingInput {
  kind: CareKind;
  title: string;
  body: string;
}

export function isCareKind(value: string): value is CareKind {
  return (CARE_KINDS as readonly string[]).includes(value);
}

/**
 * Groups items into the four care buckets. Records of other kinds (notes,
 * fronts, …) are intentionally ignored so this section never claims data it
 * does not own.
 */
export function groupByCareKind<T extends Pick<CareItem, "kind">>(
  items: readonly T[]
): Record<CareKind, T[]> {
  const grouped: Record<CareKind, T[]> = {
    comfort: [],
    phrase: [],
    orientation: [],
    sensory: [],
  };

  for (const item of items) {
    if (isCareKind(item.kind)) grouped[item.kind].push(item);
  }

  return grouped;
}

export type ComfortUrlResult =
  | { ok: true; url: string }
  | { ok: false; reason: "empty" | "unsupported" };

/**
 * Normalizes a comfort link. Only http(s) is accepted — `javascript:` and
 * `data:` URLs are rejected before they can reach an anchor href. A missing
 * scheme gets `https://` so a member can paste "exemplo.com/musica".
 */
export function normalizeComfortUrl(raw: string): ComfortUrlResult {
  const trimmed = raw.trim();
  if (!trimmed) return { ok: false, reason: "empty" };

  const candidate = /^[a-z][a-z0-9+.-]*:/i.test(trimmed) ? trimmed : `https://${trimmed}`;

  let parsed: URL;
  try {
    parsed = new URL(candidate);
  } catch {
    return { ok: false, reason: "unsupported" };
  }

  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    return { ok: false, reason: "unsupported" };
  }

  return { ok: true, url: parsed.toString() };
}

/** Current value of a single-value setting (orientation, sensory note). */
export function settingValue<T extends Pick<CareItem, "kind" | "body">>(
  items: readonly T[],
  kind: CareKind
): string {
  const match = items.find((item) => item.kind === kind);
  return match ? match.body.trim() : "";
}

/**
 * Payload for creating/updating a single-value setting. The canonical title
 * keeps the record recognizable in the parent list without leaking content.
 */
export function upsertSettingInput(kind: CareKind, value: string): SettingInput {
  return {
    kind,
    title: CARE_KIND_LABELS[kind],
    body: value.trim(),
  };
}

/** Immutable tag toggle; blanks are ignored and duplicates collapse. */
export function toggleTag(tags: readonly string[], tag: string): string[] {
  const next = tag.trim();
  if (!next) return [...tags];
  return tags.includes(next) ? tags.filter((entry) => entry !== next) : [...tags, next];
}

/** Reads `extra.tags` defensively — anything that is not a string array is ignored. */
export function sensoryTagsFromExtra(extra: Record<string, unknown>): string[] {
  const raw = extra.tags;
  if (!Array.isArray(raw)) return [];
  return raw.filter((entry): entry is string => typeof entry === "string" && entry.trim().length > 0);
}

/** Phrases that can be shown full-screen: non-blank titles only. */
export function phraseItems<T extends Pick<CareItem, "kind" | "title">>(items: readonly T[]): T[] {
  return items.filter((item) => item.kind === "phrase" && item.title.trim().length > 0);
}
