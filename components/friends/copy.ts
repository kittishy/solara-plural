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
  defaultScope: [
    "Padrão desta amizade",
    "Friendship default",
    "Por defecto para esta amistad",
  ],
  defaultHelp: [
    "Vale para membros atuais e novos, sem prazo. As exceções individuais e seus prazos ficam como estão.",
    "Applies indefinitely to new members and current members without an override. Individual overrides and their time limits stay in place.",
    "Se aplica a los miembros actuales y nuevos sin límite de tiempo. Se conservan las excepciones individuales y sus plazos.",
  ],
  chooseDuration: [
    "Escolha um novo prazo",
    "Choose a new duration",
    "Elige un nuevo plazo",
  ],
  current: ["Atual", "Current", "Actual"],
  exception: ["Exceção", "Override", "Excepción"],
  exceptions: [
    "Exceções mantidas",
    "Overrides kept",
    "Excepciones conservadas",
  ],
  inherit: [
    "Usar o padrão da amizade",
    "Use the friendship default",
    "Usar la opción predeterminada",
  ],
  restore: [
    "Voltar ao padrão",
    "Restore default",
    "Restablecer la opción predeterminada",
  ],
  inheritHelp: [
    "Ao salvar, este membro seguirá o padrão da amizade, sem prazo individual.",
    "Saving removes this member’s override and time limit. The friendship default will apply.",
    "Al guardar se elimina la excepción y su plazo. Este miembro seguirá la configuración de la amistad.",
  ],
  saveDefault: ["Salvar padrão", "Save default", "Guardar como predeterminado"],
  privateNotes: [
    "As notas continuam privadas.",
    "Notes stay private.",
    "Las notas siguen siendo privadas.",
  ],
  applyAll: [
    "Aplicar a todos os membros atuais",
    "Apply to all current members",
    "Aplicar a todos los miembros actuales",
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
    "Ao salvar, todos os membros ativos terão uma exceção com esta escolha. Ela substitui as permissões e os prazos atuais. Novos membros seguem o padrão da amizade.",
    "Saving sets an individual override for each active member, replacing their current access and time limits. New members follow the friendship default.",
    "Al guardar se establece una excepción para cada miembro activo y se reemplazan los permisos y plazos actuales. Los miembros nuevos siguen la configuración de la amistad.",
  ],
} as const satisfies Record<string, readonly [string, string, string]>;
export function friendCopy(language: Language) {
  const index = language === "pt-BR" ? 0 : language === "en" ? 1 : 2;
  return (key: keyof typeof words) => words[key][index];
}
