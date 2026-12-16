import type { Language } from "@/lib/i18n";
import { todayCopy } from "./today-i18n";
import type { ItemInput, PanelMember, RecordItem } from "./types";
import { memberNames } from "./TodayLogic";

export type NoteSource = {
  id: string;
  title: string | null;
  isPrivate: number | boolean;
  updatedAt: string;
};
export type HistorySource = { id: string; memberIds: string[]; startedAt: string };

// Read-only references. Never pass these to backup, trash or mutation handlers.
export function daySources(notes: NoteSource[], history: HistorySource[], members: PanelMember[], hide: boolean, language: Language = "pt-BR"): RecordItem[] {
  const c = todayCopy[language];
  function row(kind: string, id: string, title: string, date: string): RecordItem {
    return { id: kind + ":" + id, kind, title, body: "", memberId: null,
      date, createdAt: date, updatedAt: date, extra: {} };
  }
  return [
    ...history.map(front => row("front", front.id,
      c.front + " · " + (memberNames(front.memberIds, members, language).join(", ") || c.anonymous), front.startedAt)),
    ...notes.filter(note => !hide && (note.isPrivate === 0 || note.isPrivate === false))
      .map(note => row("note", note.id, note.title || c.noteUpdated, note.updatedAt)),
  ];
}

export class SessionChanged extends Error {
  constructor(language: Language) { super(todayCopy[language].changed); }
}

export class RecordConflict extends Error {
  constructor(language: Language) { super(todayCopy[language].conflict); }
}

async function requestFor(systemId: string, path: string, language: Language, options: RequestInit = {}) {
  const c = todayCopy[language];
  const response = await fetch(path, {
    ...options,
    cache: "no-store",
    credentials: "same-origin",
    headers: { "X-Solara-System": systemId, ...options.headers },
  }).catch(() => null);
  if (!response) throw new Error(c.network);
  if ([401, 403].includes(response.status)) throw new SessionChanged(language);
  if (response.status === 409) throw new RecordConflict(language);
  const result = await response.json().catch(() => null);
  if (!response.ok || result?.success !== true) {
    throw new Error(c.failed);
  }
  return result.data;
}

export async function readPanel<T>(systemId: string, path: string, language: Language): Promise<T> {
  return requestFor(systemId, path, language);
}

export async function saveRecord(
  systemId: string,
  method: "POST" | "PATCH" | "DELETE",
  input: Partial<ItemInput> & { id?: string; expectedUpdatedAt?: string },
  language: Language = "pt-BR",
): Promise<RecordItem | null> {
  const c = todayCopy[language];
  // Check before sending text. The server checks the bound account again on
  // the actual request in case another tab signed in during this round trip.
  const session = await fetch("/api/auth/session", { credentials: "same-origin", cache: "no-store" })
    .catch(() => null);
  if (!session?.ok) throw new Error(c.confirmAccount);
  if ((await session.json().catch(() => null))?.user?.id !== systemId) throw new SessionChanged(language);
  const deleting = method === "DELETE";
  const path = "/api/continuity" + (deleting ? "?id=" + encodeURIComponent(input.id ?? "") : "");
  const result = await requestFor(systemId, path, language, {
    method,
    headers: { "Content-Type": "application/json" },
    body: deleting ? undefined : JSON.stringify(input),
  });
  if (!(deleting ? result?.ok : result?.item?.id)) {
    throw new Error(c.confirmSave);
  }
  return deleting ? null : result.item;
}
