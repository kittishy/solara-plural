import type { Language } from "@/lib/i18n";

const pt = {
  select: "Selecionar",
  visible: "Marcar visíveis",
  clear: "Desmarcar todos",
  count: (n: number) => n === 1 ? "1 membro selecionado" : `${n} membros selecionados`,
  hint: "A busca desmarca quem sair dos resultados.",
  review: (n: number) => n === 1 ? "Excluir 1 membro?" : `Excluir ${n} membros?`,
  warning: "Os perfis, vínculos e campos personalizados desta lista serão excluídos para sempre. Quem estiver na frente vai sair dela.",
  done: (n: number) => n === 1 ? "1 membro excluído." : `${n} membros excluídos.`,
  conflict: "A lista mudou. Confira os membros e selecione novamente.",
  error: "Não foi possível confirmar a exclusão. Confira a lista antes de tentar novamente.",
};

export const selectionCopy: Record<Language, typeof pt> = {
  "pt-BR": pt,
  en: {
    select: "Select",
    visible: "Select visible",
    clear: "Deselect all",
    count: n => n === 1 ? "1 member selected" : `${n} members selected`,
    hint: "Searching deselects members outside the results.",
    review: n => n === 1 ? "Delete 1 member?" : `Delete ${n} members?`,
    warning: "These profiles, relationships and custom field values will be permanently deleted. Anyone currently in front will be removed from it.",
    done: n => n === 1 ? "1 member deleted." : `${n} members deleted.`,
    conflict: "The list changed. Check the members and select again.",
    error: "Couldn’t confirm deletion. Check the list before trying again.",
  },
  es: {
    select: "Seleccionar",
    visible: "Marcar visibles",
    clear: "Desmarcar todos",
    count: n => n === 1 ? "1 miembro seleccionado" : `${n} miembros seleccionados`,
    hint: "La búsqueda desmarca a quienes salen de los resultados.",
    review: n => n === 1 ? "¿Eliminar 1 miembro?" : `¿Eliminar ${n} miembros?`,
    warning: "Estos perfiles, vínculos y valores de campos personalizados se eliminarán para siempre. Quienes estén al frente saldrán de él.",
    done: n => n === 1 ? "1 miembro eliminado." : `${n} miembros eliminados.`,
    conflict: "La lista cambió. Revisa los miembros y vuelve a seleccionar.",
    error: "No se pudo confirmar la eliminación. Revisa la lista antes de volver a intentarlo.",
  },
};
