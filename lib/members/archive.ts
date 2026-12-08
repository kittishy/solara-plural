import { apiFetcher } from '@/lib/swr';

export const archiveListKey = '/api/members?archived=1&limit=500';

export async function fetchArchivedMembers<T>(key: string) {
  type Page = { data: T[]; total: number };
  const first = await apiFetcher<Page>(key);
  const data = [...first.data];
  while (data.length > 0 && data.length < first.total) {
    const next = await apiFetcher<Page>(`${key}&offset=${data.length}`);
    if (!next.data.length) break;
    data.push(...next.data);
  }
  return { data, total: first.total };
}

export const archiveCopy = {
  'pt-BR': {
    active: 'Ativos', archived: 'Arquivados', empty: 'Nenhum membro arquivado',
    archive: 'Arquivar membro', restore: 'Reativar membro',
    help: 'O arquivo preserva o perfil e o histórico. Você pode reativar este membro em Membros → Arquivados.',
    restoreHelp: 'Ao reativar, as amizades com quem você compartilhava este perfil voltam a vê-lo com as permissões anteriores.',
    front: 'Remova este membro da frente atual para arquivá-lo.', failed: 'Não foi possível salvar. Tente novamente.',
    saved: 'Membro arquivado.', restored: 'Membro reativado.',
  },
  en: {
    active: 'Active', archived: 'Archived', empty: 'No archived members',
    archive: 'Archive member', restore: 'Restore member',
    help: 'Archiving preserves the profile and history. You can restore this member under Members → Archived.',
    restoreHelp: 'When you restore this profile, friends you shared it with can see it again with their previous permissions.',
    front: 'Remove this member from the current front before archiving.', failed: 'Could not save. Try again.',
    saved: 'Member archived.', restored: 'Member restored.',
  },
  es: {
    active: 'Activos', archived: 'Archivados', empty: 'Ningún miembro archivado',
    archive: 'Archivar miembro', restore: 'Reactivar miembro',
    help: 'El archivo conserva el perfil y el historial. Puedes reactivar este miembro en Miembros → Archivados.',
    restoreHelp: 'Al reactivar este perfil, las amistades con las que lo compartías vuelven a verlo con sus permisos anteriores.',
    front: 'Quita a este miembro del front actual antes de archivarlo.', failed: 'No se pudo guardar. Inténtalo de nuevo.',
    saved: 'Miembro archivado.', restored: 'Miembro reactivado.',
  },
} as const;
