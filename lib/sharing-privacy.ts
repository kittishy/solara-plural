import type { Language } from "@/lib/i18n";

export const sharingPrivacy = {
  en: {
    privateTitle: "What stays private",
    privateText: "Friends cannot read your notes, front notes or front history. Hidden members do not appear in their view.",
    sharedTitle: "What friends can see",
    sharedText: "Friends see your system profile. You choose which members to share with each friend. When a shared member is fronting, that friend can see them in your current front.",
  },
  "pt-BR": {
    privateTitle: "O que fica privado",
    privateText: "Amizades não têm acesso às suas notas, às anotações da frente ou ao histórico de frente. Membros ocultos não aparecem para elas.",
    sharedTitle: "O que as amizades veem",
    sharedText: "Amizades veem o perfil do seu sistema. Você escolhe quais membros compartilhar com cada amizade. Quando um membro compartilhado está na frente, essa amizade pode vê-lo na frente atual.",
  },
  es: {
    privateTitle: "Qué se mantiene privado",
    privateText: "Tus amistades no pueden leer tus notas, las anotaciones del frente ni el historial de frentes. Los miembros ocultos no aparecen en su vista.",
    sharedTitle: "Qué pueden ver tus amistades",
    sharedText: "Tus amistades ven el perfil de tu sistema. Tú eliges qué miembros compartir con cada amistad. Cuando un miembro compartido está al frente, esa amistad puede verlo en el frente actual.",
  },
} satisfies Record<Language, Record<"privateTitle" | "privateText" | "sharedTitle" | "sharedText", string>>;
