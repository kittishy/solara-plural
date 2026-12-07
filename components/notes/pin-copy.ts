import type { Language } from '@/lib/i18n';

export const pinCopy = {
  'pt-BR': {
    label: 'Fixar no Início',
    hint: 'Uma nota por vez. Só o título aparece no seu Início.',
    pinned: 'Nota fixada',
  },
  en: {
    label: 'Pin to Home',
    hint: 'One note at a time. Only its title appears on your Home screen.',
    pinned: 'Pinned note',
  },
  es: {
    label: 'Fijar en Inicio',
    hint: 'Una nota a la vez. Solo el título se muestra en tu Inicio.',
    pinned: 'Nota fijada',
  },
} satisfies Record<Language, { label: string; hint: string; pinned: string }>;
