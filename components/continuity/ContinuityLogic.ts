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
export function daySources(notes: NoteSource[], history: HistorySource[], members: PanelMember[], hide: boolean): RecordItem[] {
  function row(kind: string, id: string, title: string, date: string): RecordItem {
    return { id: kind + ":" + id, kind, title, body: "", memberId: null,
      date, createdAt: date, updatedAt: date, extra: {} };
  }
  return [
    ...history.map(front => row("front", front.id,
      "Frente · " + (memberNames(front.memberIds, members).join(", ") || "Sem identificação"), front.startedAt)),
    ...notes.filter(note => !hide && (note.isPrivate === 0 || note.isPrivate === false))
      .map(note => row("note", note.id, note.title || "Nota atualizada", note.updatedAt)),
  ];
}

export class SessionChanged extends Error {
  constructor() { super("A conta mudou ou a sessão terminou. Abra a página novamente."); }
}

export class RecordConflict extends Error {
  constructor() { super("O registro mudou. Confira a versão atual antes de tentar de novo."); }
}

async function requestFor(systemId: string, path: string, options: RequestInit = {}) {
  const response = await fetch(path, {
    ...options,
    cache: "no-store",
    credentials: "same-origin",
    headers: { "X-Solara-System": systemId, ...options.headers },
  }).catch(() => null);
  if (!response) throw new Error("Sem conexão. Tente de novo em instantes.");
  if ([401, 403].includes(response.status)) throw new SessionChanged();
  if (response.status === 409) throw new RecordConflict();
  const result = await response.json().catch(() => null);
  if (!response.ok || result?.success !== true) {
    throw new Error("Não foi possível concluir. Confira os dados e tente de novo.");
  }
  return result.data;
}

export async function readPanel<T>(systemId: string, path: string): Promise<T> {
  return requestFor(systemId, path);
}

export async function saveRecord(
  systemId: string,
  method: "POST" | "PATCH" | "DELETE",
  input: Partial<ItemInput> & { id?: string; expectedUpdatedAt?: string },
): Promise<RecordItem | null> {
  // Check before sending text. The server checks the bound account again on
  // the actual request in case another tab signed in during this round trip.
  const session = await fetch("/api/auth/session", { credentials: "same-origin", cache: "no-store" })
    .catch(() => null);
  if (!session?.ok) throw new Error("Não foi possível confirmar a conta. Tente novamente.");
  if ((await session.json().catch(() => null))?.user?.id !== systemId) throw new SessionChanged();
  const deleting = method === "DELETE";
  const path = "/api/continuity" + (deleting ? "?id=" + encodeURIComponent(input.id ?? "") : "");
  const result = await requestFor(systemId, path, {
    method,
    headers: { "Content-Type": "application/json" },
    body: deleting ? undefined : JSON.stringify(input),
  });
  if (!(deleting ? result?.ok : result?.item?.id)) {
    throw new Error("Não foi possível confirmar a alteração.");
  }
  return deleting ? null : result.item;
}
