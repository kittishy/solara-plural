import type { Language } from "@/lib/i18n";

export const careMessages = {
  title: {"pt-BR": "Cuidado", "en": "Care", "es": "Cuidado"},
  subtitle: {"pt-BR": "Conforto, frases e ajustes sensoriais. Nada carrega ou abre sozinho.", "en": "Comfort, phrases and sensory preferences. Nothing loads or opens automatically.", "es": "Consuelo, frases y preferencias sensoriales. Nada se carga ni se abre automáticamente."},
  categories: {"pt-BR": "Categorias de cuidado", "en": "Care categories", "es": "Categorías de cuidado"},
  comfort: {"pt-BR": "Conforto", "en": "Comfort", "es": "Consuelo"},
  phrase: {"pt-BR": "Frases", "en": "Phrases", "es": "Frases"},
  orientation: {"pt-BR": "Orientação", "en": "Orientation", "es": "Orientación"},
  sensory: {"pt-BR": "Sensorial", "en": "Sensory", "es": "Sensorial"},
  emptyComfort: {"pt-BR": "Nenhum link de conforto ainda", "en": "No comfort links yet", "es": "Todavía no hay enlaces de consuelo"},
  emptyComfortHint: {"pt-BR": "Adicione uma playlist, um vídeo ou uma página que ajude a acalmar.", "en": "Add a playlist, video or page that helps you feel calm.", "es": "Añade una lista de reproducción, un video o una página que te ayude a relajarte."},
  emptyPhrase: {"pt-BR": "Nenhuma frase ainda", "en": "No phrases yet", "es": "Todavía no hay frases"},
  emptyPhraseHint: {"pt-BR": "Frases curtas para mostrar em tela cheia quando falar for difícil.", "en": "Short phrases to show in full screen when speaking is difficult.", "es": "Frases cortas para mostrar en pantalla completa cuando hablar sea difícil."},
  saveError: {"pt-BR": "Não foi possível salvar agora. Tente de novo.", "en": "Couldn’t save right now. Please try again.", "es": "No se pudo guardar. Vuelve a intentarlo."},
  linkNameError: {"pt-BR": "Dê um nome curto para esse link.", "en": "Give this link a short name.", "es": "Escribe un nombre corto para este enlace."},
  linkMissing: {"pt-BR": "Cole o endereço do link.", "en": "Paste the link address.", "es": "Pega la dirección del enlace."},
  linkProtocol: {"pt-BR": "Use apenas links HTTP ou HTTPS.", "en": "Use only HTTP or HTTPS links.", "es": "Usa solo enlaces HTTP o HTTPS."},
  phraseMissing: {"pt-BR": "Escreva a frase que quer mostrar.", "en": "Write the phrase you want to show.", "es": "Escribe la frase que quieres mostrar."},
  remove: {"pt-BR": "Remover", "en": "Remove", "es": "Quitar"},
  cancel: {"pt-BR": "Cancelar", "en": "Cancel", "es": "Cancelar"},
  saved: {"pt-BR": "Salvo neste sistema.", "en": "Saved to this system.", "es": "Se guardó en este sistema."},
  invalidLink: {"pt-BR": "link inválido", "en": "invalid link", "es": "enlace no válido"},
  linkName: {"pt-BR": "Nome do link", "en": "Link name", "es": "Nombre del enlace"},
  linkExample: {"pt-BR": "Playlist calma", "en": "Calming playlist", "es": "Lista de música relajante"},
  linkUrl: {"pt-BR": "Endereço", "en": "Address", "es": "Dirección"},
  addLink: {"pt-BR": "Adicionar link", "en": "Add link", "es": "Añadir enlace"},
  newPhrase: {"pt-BR": "Nova frase", "en": "New phrase", "es": "Nueva frase"},
  phraseExample: {"pt-BR": "Estou aqui. Sem pressa.", "en": "I’m here. Take your time.", "es": "Estoy aquí. Sin prisa."},
  addPhrase: {"pt-BR": "Adicionar frase", "en": "Add phrase", "es": "Añadir frase"},
  orientationLabel: {"pt-BR": "Orientação de agora", "en": "Orientation for now", "es": "Orientación para este momento"},
  orientationHint: {"pt-BR": "Um lembrete curto sobre quem está na frente e o que ajuda neste momento.", "en": "A short reminder of who’s fronting and what helps right now.", "es": "Un breve recordatorio de quién está en front y qué ayuda en este momento."},
  orientationExample: {"pt-BR": "Agora é a Ana. Podem falar devagar.", "en": "It’s Ana now. Please speak slowly.", "es": "Ahora está Ana. Por favor, hablen despacio."},
  saveOrientation: {"pt-BR": "Salvar orientação", "en": "Save orientation", "es": "Guardar orientación"},
  sensoryLabel: {"pt-BR": "O que ajuda agora", "en": "What helps right now", "es": "Qué ayuda ahora"},
  sensoryHint: {"pt-BR": "Toque para marcar. Use como lembrete, sem obrigação.", "en": "Tap to select. Use these as reminders, at your own pace.", "es": "Toca para elegir. Úsalas como recordatorios, sin presión."},
  sensoryNote: {"pt-BR": "Observação sensorial (opcional)", "en": "Sensory note (optional)", "es": "Nota sensorial (opcional)"},
  sensoryExample: {"pt-BR": "Luz indireta, sem música alta.", "en": "Indirect light, no loud music.", "es": "Luz indirecta, sin música alta."},
  saveSensory: {"pt-BR": "Salvar preferências sensoriais", "en": "Save sensory preferences", "es": "Guardar preferencias sensoriales"},
  private: {"pt-BR": "Visível apenas para o seu sistema.", "en": "Only your system can see this.", "es": "Solo tu sistema puede ver esto."},
  footer: {"pt-BR": "Links só abrem quando você toca. Frases ficam em tela cheia até você fechar.", "en": "Links open only when you tap them. Phrases stay in full screen until you close them.", "es": "Los enlaces se abren solo cuando los tocas. Las frases se ven en pantalla completa hasta que las cierres."},
  fullScreen: {"pt-BR": "Frase em tela cheia", "en": "Full-screen phrase", "es": "Frase en pantalla completa"},
  closePhrase: {"pt-BR": "Fechar frase", "en": "Close phrase", "es": "Cerrar frase"},
  closeHint: {"pt-BR": "Toque em fechar quando terminar.", "en": "Tap close when you’re done.", "es": "Toca cerrar cuando termines."},
} satisfies Record<string, Record<Language, string>>;

export type CareMessage = keyof typeof careMessages;

// Keep the existing persisted preset values stable across language changes.
// A free-form tag from another client passes through unchanged.
const sensoryTerms = {
  "Luz baixa": {"pt-BR": "Luz baixa", "en": "Dim light", "es": "Luz tenue"},
  "Som baixo": {"pt-BR": "Som baixo", "en": "Low volume", "es": "Volumen bajo"},
  "Toque leve": {"pt-BR": "Toque leve", "en": "Gentle touch", "es": "Contacto suave"},
  "Sem pressa": {"pt-BR": "Sem pressa", "en": "No rush", "es": "Sin prisa"},
  "Espaço silencioso": {"pt-BR": "Espaço silencioso", "en": "Quiet space", "es": "Espacio tranquilo"},
  "Sem telas brilhantes": {"pt-BR": "Sem telas brilhantes", "en": "No bright screens", "es": "Sin pantallas brillantes"},
} satisfies Record<string, Record<Language, string>>;

export const sensoryPresets = Object.keys(sensoryTerms);

export function sensoryLabel(value: string, language: Language) {
  return Object.prototype.hasOwnProperty.call(sensoryTerms, value)
    ? sensoryTerms[value as keyof typeof sensoryTerms][language]
    : value;
}
