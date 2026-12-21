import type { Language } from "@/lib/i18n";

const pt = {
  view: "Ver perfil",
  share: "Compartilhar",
  members: "Membros",
  more: "Mais opções",
};

export const profileLabels: Record<Language, typeof pt> = {
  "pt-BR": pt,
  en: {
    view: "View profile",
    share: "Share",
    members: "Members",
    more: "More options",
  },
  es: {
    view: "Ver perfil",
    share: "Compartir",
    members: "Miembros",
    more: "Más opciones",
  },
};

// Front IDs establish order only. Display data always comes from active grants.
export function splitVisibleFront<T extends { id: string }>(
  visible: T[],
  frontIds: string[],
) {
  const remaining = new Map(visible.map((member) => [member.id, member]));
  const front: T[] = [];
  for (const id of frontIds) {
    const member = remaining.get(id);
    if (!member) continue;
    front.push(member);
    remaining.delete(id);
  }
  return { front, other: Array.from(remaining.values()) };
}
