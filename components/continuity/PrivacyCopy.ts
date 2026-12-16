import type { Language } from "@/lib/i18n";
import type { ContinuityKind } from "@/lib/continuity/types";

export const privacyMessages = {
  title: {"pt-BR": "Privacidade", "en": "Privacy", "es": "Privacidad"},
  subtitle: {"pt-BR": "Preferências, tela discreta, lixeira reversível e backup criptografado no aparelho.", "en": "Preferences, discreet screen, trash and on-device encrypted backups.", "es": "Preferencias, pantalla discreta, papelera y copias cifradas en el dispositivo."},
  preferences: {"pt-BR": "Preferências", "en": "Preferences", "es": "Preferencias"},
  prefsHint: {"pt-BR": "Ficam salvas no seu sistema e orientam como o app se apresenta.", "en": "Your system saves these settings to adjust the app’s appearance.", "es": "Tu sistema guarda estos ajustes para adaptar la apariencia de la aplicación."},
  lowStim: {"pt-BR": "Baixo estímulo", "en": "Low stimulation", "es": "Estímulos reducidos"},
  lowStimHint: {"pt-BR": "Menos movimento, menos cor, mais silêncio visual.", "en": "Less motion and softer colors.", "es": "Menos movimiento y colores más suaves."},
  noPressure: {"pt-BR": "Sem pressão", "en": "No pressure", "es": "Sin presión"},
  noPressureHint: {"pt-BR": "Esconde as contagens na tela Hoje.", "en": "Hides counts on the Today screen.", "es": "Oculta los recuentos en la pantalla Hoy."},
  saved: {"pt-BR": "Preferência salva.", "en": "Preference saved.", "es": "Preferencia guardada."},
  discreet: {"pt-BR": "Tela discreta", "en": "Discreet screen", "es": "Pantalla discreta"},
  discreetHint: {"pt-BR": "Cobre o conteúdo na hora, sem animação e sem mostrar nada sensível.", "en": "Covers the screen instantly without animation.", "es": "Cubre el contenido al instante, sin animación."},
  hide: {"pt-BR": "Ocultar tela agora", "en": "Hide screen now", "es": "Ocultar pantalla ahora"},
  trash: {"pt-BR": "Lixeira reversível", "en": "Trash", "es": "Papelera"},
  trashHint: {"pt-BR": "Você pode restaurar registros da lixeira ou apagá-los de vez.", "en": "Restore items from the trash or delete them permanently.", "es": "Puedes restaurar los registros de la papelera o eliminarlos definitivamente."},
  active: {"pt-BR": "Registros ativos", "en": "Active records", "es": "Registros activos"},
  untitled: {"pt-BR": "Sem título", "en": "Untitled", "es": "Sin título"},
  trashEmpty: {"pt-BR": "Nada na lixeira agora.", "en": "Trash is empty.", "es": "La papelera está vacía."},
  inTrash: {"pt-BR": "Na lixeira", "en": "In the trash", "es": "En la papelera"},
  restore: {"pt-BR": "Restaurar", "en": "Restore", "es": "Restaurar"},
  delete: {"pt-BR": "Apagar", "en": "Delete", "es": "Eliminar"},
  cancel: {"pt-BR": "Cancelar", "en": "Cancel", "es": "Cancelar"},
  moveLabel: {"pt-BR": "Mover {name} para a lixeira", "en": "Move {name} to trash", "es": "Mover {name} a la papelera"},
  deleteLabel: {"pt-BR": "Apagar {name} de vez", "en": "Permanently delete {name}", "es": "Eliminar {name} definitivamente"},
  backup: {"pt-BR": "Backup criptografado", "en": "Encrypted backup", "es": "Copia de seguridad cifrada"},
  backupHint: {"pt-BR": "Gerado no seu aparelho com AES-GCM e PBKDF2-SHA-256. Nada é enviado para servidores.", "en": "Created on your device with AES-GCM and PBKDF2-SHA-256. Nothing is uploaded.", "es": "Se genera en tu dispositivo con AES-GCM y PBKDF2-SHA-256. No se sube nada."},
  exportTitle: {"pt-BR": "Exportar", "en": "Export", "es": "Exportar"},
  backupPassword: {"pt-BR": "Senha do backup", "en": "Backup password", "es": "Contraseña de la copia"},
  repeatPassword: {"pt-BR": "Repetir senha", "en": "Repeat password", "es": "Repetir contraseña"},
  passwordHint: {"pt-BR": "Sem a senha não há recuperação. Anote em um lugar seguro.", "en": "Keep your password safe. You’ll need it to recover the backup.", "es": "Guarda la contraseña en un lugar seguro. La necesitarás para recuperar la copia."},
  encrypting: {"pt-BR": "Criptografando…", "en": "Encrypting…", "es": "Cifrando…"},
  download: {"pt-BR": "Baixar backup", "en": "Download backup", "es": "Descargar copia"},
  preview: {"pt-BR": "Prévia de um backup", "en": "Preview a backup", "es": "Vista previa de una copia"},
  previewHint: {"pt-BR": "Abre o arquivo, valida a senha e mostra o que há dentro. Nada é restaurado nem enviado.", "en": "Check the file and password and see what’s inside. Nothing is restored or uploaded.", "es": "Abre el archivo, verifica la contraseña y muestra el contenido. No se restaura ni se sube nada."},
  filePassword: {"pt-BR": "Senha do arquivo", "en": "File password", "es": "Contraseña del archivo"},
  chooseFile: {"pt-BR": "Escolher arquivo", "en": "Choose file", "es": "Elegir archivo"},
  decrypting: {"pt-BR": "Validando e descriptografando…", "en": "Verifying and decrypting…", "es": "Verificando y descifrando…"},
  validated: {"pt-BR": "Prévia validada", "en": "Preview verified", "es": "Vista previa verificada"},
  exported: {"pt-BR": "Exportado em", "en": "Exported on", "es": "Fecha de exportación"},
  summaryOne: {"pt-BR": "registro em", "en": "record in", "es": "registro en"},
  summaryMany: {"pt-BR": "registros em", "en": "records in", "es": "registros en"},
  previewOnly: {"pt-BR": "Apenas uma prévia. Nenhum registro foi restaurado ou enviado.", "en": "Preview only. No records were restored or uploaded.", "es": "Solo una vista previa. No se restauró ni se subió ningún registro."},
  discard: {"pt-BR": "Descartar prévia", "en": "Dismiss preview", "es": "Cerrar vista previa"},
  footer: {"pt-BR": "Este painel salva as preferências e os registros na sua conta. O arquivo de backup fica no seu aparelho.", "en": "This panel saves preferences and records to your account. The backup file stays on your device.", "es": "Este panel guarda tus preferencias y registros en tu cuenta. El archivo de respaldo permanece en tu dispositivo."},
  hidden: {"pt-BR": "Tela oculta", "en": "Screen hidden", "es": "Pantalla oculta"},
  paused: {"pt-BR": "Tela pausada", "en": "Screen paused", "es": "Pantalla en pausa"},
  back: {"pt-BR": "Voltar", "en": "Back", "es": "Volver"},
  prefsFailed: {"pt-BR": "Não foi possível salvar a preferência agora.", "en": "Couldn’t save your preference.", "es": "No se pudo guardar la preferencia."},
  trashFailed: {"pt-BR": "Não foi possível mover para a lixeira agora.", "en": "Couldn’t move this record to the trash.", "es": "No se pudo mover el registro a la papelera."},
  restoreFailed: {"pt-BR": "Não foi possível restaurar agora.", "en": "Couldn’t restore this record.", "es": "No se pudo restaurar el registro."},
  deleteFailed: {"pt-BR": "Não foi possível apagar agora.", "en": "Couldn’t delete this record.", "es": "No se pudo eliminar el registro."},
  shortPassword: {"pt-BR": "Use uma senha com pelo menos {min} caracteres.", "en": "Use a password with at least {min} characters.", "es": "Usa una contraseña de al menos {min} caracteres."},
  passwordMismatch: {"pt-BR": "As duas senhas precisam ser iguais.", "en": "Passwords must match.", "es": "Las contraseñas deben coincidir."},
  backupLarge: {"pt-BR": "O backup é grande demais para este aparelho.", "en": "The backup is too large for this device.", "es": "La copia es demasiado grande para este dispositivo."},
  downloaded: {"pt-BR": "Backup criptografado baixado. Guarde a senha para recuperar o conteúdo.", "en": "Encrypted backup downloaded. Keep the password to recover the contents.", "es": "Copia cifrada descargada. Guarda la contraseña para recuperar el contenido."},
  exportFailed: {"pt-BR": "Não foi possível gerar o backup agora.", "en": "Couldn’t create the backup.", "es": "No se pudo crear la copia de seguridad."},
  previewLarge: {"pt-BR": "Este arquivo é grande demais para uma prévia neste aparelho.", "en": "The file is too large to preview on this device.", "es": "El archivo es demasiado grande para verlo en este dispositivo."},
  invalidJson: {"pt-BR": "O arquivo não é um JSON válido.", "en": "The file is not valid JSON.", "es": "El archivo no es un JSON válido."},
  invalidEnvelope: {"pt-BR": "Este arquivo não é um backup criptografado do Solara.", "en": "This file is not an encrypted Solara backup.", "es": "Este archivo no es una copia cifrada de Solara."},
  shortFilePassword: {"pt-BR": "Digite a senha do arquivo. Use pelo menos {min} caracteres.", "en": "Enter the file password. Use at least {min} characters.", "es": "Escribe la contraseña del archivo. Usa al menos {min} caracteres."},
  importFailed: {"pt-BR": "Não foi possível validar o arquivo.", "en": "Couldn’t verify the file.", "es": "No se pudo verificar el archivo."},
  invalidBackup: {"pt-BR": "O backup não é um objeto válido.", "en": "The backup is invalid.", "es": "La copia no es válida."},
  invalidFormat: {"pt-BR": "Formato de backup desconhecido.", "en": "Unknown backup format.", "es": "Formato de copia desconocido."},
  invalidVersion: {"pt-BR": "Versão de backup não suportada.", "en": "Unsupported backup version.", "es": "Versión de copia no compatible."},
  invalidDate: {"pt-BR": "Data de exportação inválida.", "en": "Invalid export date.", "es": "Fecha de exportación no válida."},
  missingRecords: {"pt-BR": "Lista de registros ausente.", "en": "The list of records is missing.", "es": "Falta la lista de registros."},
  invalidRecords: {"pt-BR": "Há registros com formato inválido.", "en": "Some records have an invalid format.", "es": "Hay registros con formato no válido."},
  invalidEncoding: {"pt-BR": "Codificação inválida no arquivo.", "en": "Invalid file encoding.", "es": "Codificación de archivo no válida."},
  cryptoUnavailable: {"pt-BR": "O navegador não oferece criptografia segura para o backup.", "en": "This browser can’t securely encrypt backups.", "es": "Este navegador no permite cifrar las copias de forma segura."},
  decryptFailed: {"pt-BR": "Não foi possível descriptografar. Verifique a senha e o arquivo.", "en": "Couldn’t decrypt the backup. Check the password and file.", "es": "No se pudo descifrar la copia. Comprueba la contraseña y el archivo."},
  invalidContent: {"pt-BR": "O conteúdo descriptografado não é um backup válido.", "en": "The decrypted contents are not a valid backup.", "es": "El contenido descifrado no es una copia válida."},
  record: {"pt-BR": "Registro", "en": "Record", "es": "Registro"},
} satisfies Record<string, Record<Language, string>>;
export type PrivacyMessage = keyof typeof privacyMessages;

const kinds = {
  context: {"pt-BR": "Contexto", "en": "Context", "es": "Contexto"},
  handoff: {"pt-BR": "Passagem de front", "en": "Handoff", "es": "Relevo"},
  uncertain: {"pt-BR": "Front incerto", "en": "Uncertain front", "es": "Front incierto"},
  aware: {"pt-BR": "Coconsciência", "en": "Co-consciousness", "es": "Coconsciencia"},
  checkin: {"pt-BR": "Check-in", "en": "Check-in", "es": "Registro de estado"},
  letter: {"pt-BR": "Carta", "en": "Letter", "es": "Carta"},
  board: {"pt-BR": "Mural", "en": "Board", "es": "Tablón"},
  poll: {"pt-BR": "Enquete", "en": "Poll", "es": "Encuesta"},
  conditional: {"pt-BR": "Recado condicional", "en": "Conditional message", "es": "Mensaje condicional"},
  thanks: {"pt-BR": "Gratidão", "en": "Gratitude", "es": "Gratitud"},
  event: {"pt-BR": "Evento", "en": "Event", "es": "Evento"},
  task: {"pt-BR": "Tarefa", "en": "Task", "es": "Tarea"},
  agreement: {"pt-BR": "Acordo", "en": "Agreement", "es": "Acuerdo"},
  inventory: {"pt-BR": "Inventário", "en": "Inventory", "es": "Inventario"},
  wish: {"pt-BR": "Desejo", "en": "Wish", "es": "Deseo"},
  library: {"pt-BR": "Biblioteca", "en": "Library", "es": "Biblioteca"},
  diary: {"pt-BR": "Diário", "en": "Journal", "es": "Diario"},
  comfort: {"pt-BR": "Conforto", "en": "Comfort", "es": "Consuelo"},
  phrase: {"pt-BR": "Frase", "en": "Phrase", "es": "Frase"},
  orientation: {"pt-BR": "Orientação", "en": "Orientation", "es": "Orientación"},
  sensory: {"pt-BR": "Sensorial", "en": "Sensory", "es": "Sensorial"},
  profile: {"pt-BR": "Perfil", "en": "Profile", "es": "Perfil"},
  memory: {"pt-BR": "Memória", "en": "Memory", "es": "Recuerdo"},
  relationship: {"pt-BR": "Relação", "en": "Relationship", "es": "Relación"},
  garden: {"pt-BR": "Jardim", "en": "Garden", "es": "Jardín"},
  capsule: {"pt-BR": "Cápsula do tempo", "en": "Time capsule", "es": "Cápsula del tiempo"},
  space: {"pt-BR": "Espaço", "en": "Space", "es": "Espacio"},
  year: {"pt-BR": "Retrospectiva", "en": "Year in review", "es": "Resumen del año"},
  preferences: {"pt-BR": "Preferências", "en": "Preferences", "es": "Preferencias"},
  note: {"pt-BR": "Nota", "en": "Note", "es": "Nota"},
  front: {"pt-BR": "Front", "en": "Front", "es": "Front"},
} satisfies Record<ContinuityKind | "note" | "front", Record<Language, string>>;

export function recordKind(kind: string, language: Language) {
  return Object.prototype.hasOwnProperty.call(kinds, kind)
    ? kinds[kind as keyof typeof kinds][language]
    : privacyMessages.record[language];
}

export function backupSummary(count: number, fileName: string, language: Language) {
  const noun = count === 1 ? privacyMessages.summaryOne : privacyMessages.summaryMany;
  return `${count.toLocaleString(language)} ${noun[language]} ${fileName}`;
}

// Only errors we control may enter the UI. Never expose raw platform or file errors.
export class BackupIssue extends Error {
  constructor(readonly key: PrivacyMessage, minimum?: number) {
    super(privacyMessages[key]["pt-BR"].replace("{min}", String(minimum)));
  }
}

export function backupIssue(error: unknown, fallback: "importFailed" | "exportFailed"): PrivacyMessage {
  return error instanceof BackupIssue ? error.key : fallback;
}
