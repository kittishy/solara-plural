import type { Language } from "@/lib/i18n";

export type Draft = {
  id: string;
  systemId: string;
  body: string;
  language?: Language;
  date: string;
};

export async function syncDraft(draft: Draft): Promise<"saved" | "account" | "retry"> {
  const options = { cache: "no-store", credentials: "same-origin" } as const;
  try {
    const session = await fetch("/api/auth/session", options);
    if (!session.ok) return "retry";
    if ((await session.json())?.user?.id !== draft.systemId) return "account";
    const result = await fetch("/api/continuity", {
      ...options,
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(draft),
    });
    if (result.status === 409 || result.status === 401) return "account";
    return result.ok && (await result.json()).success === true ? "saved" : "retry";
  } catch {
    return "retry";
  }
}
