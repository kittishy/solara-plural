import type { Language } from "@/lib/i18n";
import type { FriendMemberFieldVisibility } from "@/lib/friends";

export const profileFields = [
  "pronouns",
  "avatarUrl",
  "color",
  "description",
  "role",
  "tags",
] as const satisfies readonly (keyof FriendMemberFieldVisibility)[];
const words = {
  pronouns: ["Pronomes", "Pronouns", "Pronombres"],
  avatarUrl: ["Foto", "Photo", "Foto"],
  color: ["Cor", "Color", "Color"],
  description: ["Descrição", "Description", "Descripción"],
  role: ["Função", "Role", "Rol"],
  tags: ["Etiquetas", "Tags", "Etiquetas"],
  custom: ["Escolher campos", "Choose fields", "Elegir campos"],
  customHelp: [
    "O nome e a presença no front ficam visíveis. Escolha o que mais compartilhar.",
    "The name and fronting status will be visible. Choose what else to share.",
    "El nombre y la presencia en el front serán visibles. Elige qué más compartir.",
  ],
  defaultNotice: [
    "Ao aceitar uma amizade, os perfis completos dos membros ativos e quem está no front ficam visíveis por padrão. As notas continuam privadas.",
    "Once a friendship is accepted, full profiles of active members and who’s fronting are shared by default. Notes stay private.",
    "Al aceptar una amistad, se comparten por defecto los perfiles completos de los miembros activos y quién está en el front. Las notas siguen siendo privadas.",
  ],
  singletNotice: [
    "Ao aceitar a amizade, você poderá ver os perfis que o sistema compartilhar com você.",
    "Once you accept, you can see the profiles this system shares with you.",
    "Al aceptar, podrás ver los perfiles que el sistema comparta contigo.",
  ],
  manage: [
    "Amigos veem os perfis completos e o front por padrão. Use o escudo de cada amizade para escolher o que compartilhar.",
    "Friends see full profiles and who’s fronting by default. Use the shield beside a friend to choose what to share.",
    "Tus amistades ven los perfiles completos y el front por defecto. Usa el escudo junto a cada amistad para elegir qué compartir.",
  ],
  defaultFull: [
    "Completo (padrão)",
    "Full (default)",
    "Completo (por defecto)",
  ],
  applyAll: [
    "Aplicar a todos os membros atuais",
    "Apply to all current members",
    "Aplicar a todos los miembros actuales",
  ],
  future: [
    "Membros adicionados depois terão o perfil completo visível por padrão.",
    "Members added later will share full profiles by default.",
    "Los miembros que añadas después compartirán su perfil completo por defecto.",
  ],
  permissions: ["O que compartilhar", "What to share", "Qué compartir"],
  saved: [
    "Compartilhamento atualizado.",
    "Sharing updated.",
    "Se actualizó el acceso.",
  ],
  empty: [
    "Nenhum perfil compartilhado com você.",
    "No profiles shared with you.",
    "No hay perfiles compartidos contigo.",
  ],
  search: ["Buscar por nome", "Search by name", "Buscar por nombre"],
  noMatch: [
    "Nenhum perfil com esse nome.",
    "No matching profiles.",
    "No hay perfiles con ese nombre.",
  ],
  minimal: [
    "Só o nome está disponível neste perfil.",
    "Only the name is available on this profile.",
    "Solo se muestra el nombre en este perfil.",
  ],
  shared: [
    "Só aparecem os campos que esta conta compartilhou com você.",
    "You can only see fields this account shared with you.",
    "Solo verás los campos que esta cuenta compartió contigo.",
  ],
  frontAccess: [
    "Quando um membro compartilhado está no front, essa informação também aparece para esta pessoa.",
    "This person can also see when a shared member is fronting.",
    "Esta persona también puede ver cuándo un miembro compartido está en el front.",
  ],
  bulk: [
    "Ao salvar, você substitui os campos e prazos individuais de todos os membros ativos para esta amizade.",
    "Saving replaces individual fields and time limits for all active members for this friend.",
    "Al guardar, reemplazas los campos y plazos individuales de todos los miembros activos para esta amistad.",
  ],
} as const satisfies Record<string, readonly [string, string, string]>;
export function friendCopy(language: Language) {
  const index = language === "pt-BR" ? 0 : language === "en" ? 1 : 2;
  return (key: keyof typeof words) => words[key][index];
}
