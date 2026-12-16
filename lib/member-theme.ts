export type MemberTheme = "light" | "dark";
export type MemberThemes = Record<string, MemberTheme>;
export type ThemeFront = {
  systemId: string;
  memberIds: string[];
  memberTiers?: Record<string, string>;
  endedAt?: unknown;
};

export const MEMBER_THEME_CHANGED = "solara:member-theme";
export const MEMBER_THEME_PREFIX = "solara.member-theme.v1.";

async function digest(parts: string[]) {
  const bytes = new TextEncoder().encode(JSON.stringify(parts));
  const hash = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(hash), (value) => value.toString(16).padStart(2, "0")).join("");
}

export const memberThemeKey = (account: string, member: string) => digest(["member", account, member]);
const storageKey = async (account: string) => MEMBER_THEME_PREFIX + await digest(["account", account]);

function parse(raw: string | null): MemberThemes {
  if (!raw) return {};
  try {
    const data: unknown = JSON.parse(raw);
    if (!data || typeof data !== "object" || Array.isArray(data)) return {};
    const themes: MemberThemes = {};
    for (const [key, value] of Object.entries(data)) {
      if (/^[0-9a-f]{64}$/.test(key) && (value === "light" || value === "dark")) themes[key] = value;
    }
    return themes;
  } catch { return {}; }
}

export async function readMemberThemes(storage: Pick<Storage, "getItem">, account: string) {
  return parse(storage.getItem(await storageKey(account)));
}

export async function storeMemberTheme(
  storage: Pick<Storage, "setItem" | "removeItem" | "getItem">,
  account: string,
  member: string,
  mode: MemberTheme | undefined,
) {
  if (!account || !member) throw new Error("Missing account or member");
  const [key, id] = await Promise.all([storageKey(account), memberThemeKey(account, member)]);
  const themes = parse(storage.getItem(key));
  if (mode) themes[id] = mode;
  else delete themes[id];
  if (Object.keys(themes).length) storage.setItem(key, JSON.stringify(themes));
  else storage.removeItem(key);
}

export async function frontTheme(account: string, front: ThemeFront | null, preferences: MemberThemes) {
  if (!account || !front || front.systemId !== account || front.endedAt || front.memberIds?.length !== 1) return;
  const id = front.memberIds[0];
  if (!id || ["background", "coconscious"].includes(front.memberTiers?.[id] ?? "")) return;
  return preferences[await memberThemeKey(account, id)];
}
