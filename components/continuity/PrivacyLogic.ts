/**
 * PrivacyLogic — pure helpers and WebCrypto primitives behind the Privacy
 * section.
 *
 * Scope is deliberately honest:
 * - preferences live in a `preferences` record through the authenticated API;
 * - trash is reversible because it only writes an `extra.trashedAt` marker;
 * - backups are encrypted locally (AES-GCM, PBKDF2-SHA-256) and never leave
 *   the device. Nothing is persisted here.
 *
 * Items are typed structurally so this module does not depend on the shared
 * `./types` module (owned elsewhere).
 */

export const BACKUP_FORMAT = "solara-continuity-backup" as const;
export const BACKUP_VERSION = 1 as const;
export const MIN_PASSWORD_LENGTH = 8;
export const PREFERENCES_KIND = "preferences";
export const TRASH_MARKER = "trashedAt";

const PBKDF2_ITERATIONS = 310_000;
const MIN_ITERATIONS = 210_000;
const MAX_ITERATIONS = 2_000_000;
const SALT_BYTES = 16;
const IV_BYTES = 12;
const MAX_PAYLOAD_BYTES = 8_000_000;
export const MAX_BACKUP_BYTES = 12_000_000;
const KEY_BITS = 256;

export interface PrivacyItem {
  id: string;
  kind: string;
  title: string;
  body: string;
  extra: Record<string, unknown>;
}

export interface PrivacyPreferences {
  lowStim: boolean;
  noPressure: boolean;
}

export interface PreferencesInput {
  kind: typeof PREFERENCES_KIND;
  title: string;
  body: string;
  extra: Record<string, unknown>;
}

export interface BackupItem {
  id: string;
  kind: string;
  title: string;
  body: string;
  memberId: string | null;
  date: string | null;
  extra: Record<string, unknown>;
  createdAt: string;
  updatedAt: string;
}

export interface BackupDocument {
  format: typeof BACKUP_FORMAT;
  version: typeof BACKUP_VERSION;
  exportedAt: string;
  items: BackupItem[];
}

export interface EncryptedBackup {
  format: typeof BACKUP_FORMAT;
  version: typeof BACKUP_VERSION;
  exportedAt: string;
  itemCount: number;
  kdf: {
    name: "PBKDF2";
    hash: "SHA-256";
    iterations: number;
    salt: string;
  };
  cipher: {
    name: "AES-GCM";
    iv: string;
  };
  payload: string;
}

export type ValidationResult = { ok: true } | { ok: false; reason: string };

/* -------------------------------------------------------------------------- */
/* Preferences                                                                */
/* -------------------------------------------------------------------------- */

/**
 * Reads the two switches used by the parent. Only literal booleans count —
 * a persisted `"true"` string must never silently turn a setting on.
 */
export function parsePrivacyPreferences(items: readonly PrivacyItem[]): PrivacyPreferences {
  const record = items.find((item) => item.kind === PREFERENCES_KIND);
  return {
    lowStim: record?.extra.lowStim === true,
    noPressure: record?.extra.noPressure === true,
  };
}

/** Update payload that preserves unrelated `extra` keys. */
export function buildPreferencesInput(
  existing: PrivacyItem | null,
  preferences: PrivacyPreferences
): PreferencesInput {
  return {
    kind: PREFERENCES_KIND,
    title: "Preferências",
    body: existing?.body ?? "",
    extra: {
      ...(existing?.extra ?? {}),
      lowStim: preferences.lowStim,
      noPressure: preferences.noPressure,
    },
  };
}

/* -------------------------------------------------------------------------- */
/* Reversible trash                                                           */
/* -------------------------------------------------------------------------- */

/** A record is trashed only when the marker is a parseable ISO timestamp. */
export function isTrashed(item: Pick<PrivacyItem, "extra">): boolean {
  const marker = item.extra[TRASH_MARKER];
  return typeof marker === "string" && !Number.isNaN(Date.parse(marker));
}

/** Soft delete: writes the marker, keeps every other `extra` key intact. */
export function markTrashed<T extends Pick<PrivacyItem, "extra">>(
  item: T,
  now: string = new Date().toISOString()
): T {
  return { ...item, extra: { ...item.extra, [TRASH_MARKER]: now } };
}

/** Undo: removes only the marker. */
export function restoreTrashed<T extends Pick<PrivacyItem, "extra">>(item: T): T {
  const extra = { ...item.extra };
  delete extra[TRASH_MARKER];
  return { ...item, extra };
}

export function partitionTrashed<T extends Pick<PrivacyItem, "extra">>(
  items: readonly T[]
): { active: T[]; trashed: T[] } {
  const active: T[] = [];
  const trashed: T[] = [];
  for (const item of items) {
    if (isTrashed(item)) trashed.push(item);
    else active.push(item);
  }
  return { active, trashed };
}

/* -------------------------------------------------------------------------- */
/* Backup document validation                                                 */
/* -------------------------------------------------------------------------- */

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isBackupItem(value: unknown): value is BackupItem {
  if (!isRecord(value)) return false;
  return (
    typeof value.id === "string" &&
    value.id.length > 0 &&
    typeof value.kind === "string" &&
    value.kind.length > 0 &&
    typeof value.title === "string" &&
    typeof value.body === "string" &&
    (typeof value.memberId === "string" || value.memberId === null) &&
    (typeof value.date === "string" || value.date === null) &&
    isRecord(value.extra) &&
    typeof value.createdAt === "string" &&
    typeof value.updatedAt === "string"
  );
}

function isBackupDocument(value: unknown): value is BackupDocument {
  return validateBackupDocument(value).ok;
}

export function validateBackupDocument(value: unknown): ValidationResult {
  if (!isRecord(value)) return { ok: false, reason: "O backup não é um objeto válido." };
  if (value.format !== BACKUP_FORMAT) return { ok: false, reason: "Formato de backup desconhecido." };
  if (value.version !== BACKUP_VERSION) return { ok: false, reason: "Versão de backup não suportada." };
  if (typeof value.exportedAt !== "string" || Number.isNaN(Date.parse(value.exportedAt))) {
    return { ok: false, reason: "Data de exportação inválida." };
  }
  if (!Array.isArray(value.items)) return { ok: false, reason: "Lista de registros ausente." };
  if (!value.items.every(isBackupItem)) return { ok: false, reason: "Há registros com formato inválido." };
  return { ok: true };
}

/** Builds the plaintext document. The caller encrypts it before download. */
export function buildBackupDocument(
  items: readonly BackupItem[],
  exportedAt: string = new Date().toISOString()
): BackupDocument {
  return {
    format: BACKUP_FORMAT,
    version: BACKUP_VERSION,
    exportedAt,
    items: items.map((item) => ({
      id: item.id,
      kind: item.kind,
      title: item.title,
      body: item.body,
      memberId: item.memberId,
      date: item.date,
      extra: { ...item.extra },
      createdAt: item.createdAt,
      updatedAt: item.updatedAt,
    })),
  };
}

/* -------------------------------------------------------------------------- */
/* Base64 (no Buffer, works in browser and Node)                              */
/* -------------------------------------------------------------------------- */

const BASE64_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

export function bytesToBase64(bytes: Uint8Array): string {
  let output = "";
  for (let index = 0; index < bytes.length; index += 3) {
    const first = bytes[index] ?? 0;
    const second = bytes[index + 1] ?? 0;
    const third = bytes[index + 2] ?? 0;
    const triplet = (first << 16) | (second << 8) | third;

    output += BASE64_ALPHABET[(triplet >> 18) & 63];
    output += BASE64_ALPHABET[(triplet >> 12) & 63];
    output += index + 1 < bytes.length ? BASE64_ALPHABET[(triplet >> 6) & 63] : "=";
    output += index + 2 < bytes.length ? BASE64_ALPHABET[triplet & 63] : "=";
  }
  return output;
}

export function base64ToBytes(input: string): Uint8Array {
  const normalized = input.trim();
  if (!normalized || normalized.length % 4 !== 0 || !/^[A-Za-z0-9+/]*={0,2}$/.test(normalized)) {
    throw new Error("Base64 inválido.");
  }

  const padding = normalized.endsWith("==") ? 2 : normalized.endsWith("=") ? 1 : 0;
  const bytes = new Uint8Array((normalized.length / 4) * 3 - padding);
  let byteIndex = 0;

  for (let index = 0; index < normalized.length; index += 4) {
    const chunk = normalized.slice(index, index + 4);
    const values = [0, 0, 0, 0];
    for (let offset = 0; offset < 4; offset += 1) {
      const char = chunk[offset];
      if (!char || char === "=") continue;
      const decoded = BASE64_ALPHABET.indexOf(char);
      if (decoded < 0) throw new Error("Base64 inválido.");
      values[offset] = decoded;
    }

    const triplet = (values[0]! << 18) | (values[1]! << 12) | (values[2]! << 6) | values[3]!;
    if (byteIndex < bytes.length) bytes[byteIndex++] = (triplet >> 16) & 255;
    if (byteIndex < bytes.length) bytes[byteIndex++] = (triplet >> 8) & 255;
    if (byteIndex < bytes.length) bytes[byteIndex++] = triplet & 255;
  }

  return bytes;
}

/* -------------------------------------------------------------------------- */
/* WebCrypto: AES-GCM 256 + PBKDF2 SHA-256                                    */
/* -------------------------------------------------------------------------- */

function getSubtle(): SubtleCrypto {
  const subtle = globalThis.crypto?.subtle;
  if (!subtle) {
    throw new Error("Este ambiente não oferece WebCrypto; o backup criptografado não está disponível.");
  }
  return subtle;
}

function randomBytes(length: number): Uint8Array {
  const cryptoApi = globalThis.crypto;
  if (!cryptoApi?.getRandomValues) {
    throw new Error("Este ambiente não oferece geração segura de números aleatórios.");
  }
  const bytes = new Uint8Array(length);
  cryptoApi.getRandomValues(bytes);
  return bytes;
}

async function deriveKey(password: string, salt: Uint8Array, iterations: number): Promise<CryptoKey> {
  const subtle = getSubtle();
  const material = await subtle.importKey(
    "raw",
    new TextEncoder().encode(password),
    "PBKDF2",
    false,
    ["deriveKey"]
  );

  return subtle.deriveKey(
    {
      name: "PBKDF2",
      salt: salt as BufferSource,
      iterations,
      hash: "SHA-256",
    },
    material,
    { name: "AES-GCM", length: KEY_BITS },
    false,
    ["encrypt", "decrypt"]
  );
}

function assertPassword(password: string): void {
  if (password.length < MIN_PASSWORD_LENGTH) {
    throw new Error(`A senha precisa ter pelo menos ${MIN_PASSWORD_LENGTH} caracteres.`);
  }
}

function isBase64Of(value: unknown, byteLength: number): boolean {
  if (typeof value !== "string") return false;
  try {
    return base64ToBytes(value).length === byteLength;
  } catch {
    return false;
  }
}

export function validateEncryptedBackup(value: unknown): value is EncryptedBackup {
  if (!isRecord(value)) return false;
  if (value.format !== BACKUP_FORMAT || value.version !== BACKUP_VERSION) return false;
  if (typeof value.exportedAt !== "string" || Number.isNaN(Date.parse(value.exportedAt))) return false;
  if (typeof value.itemCount !== "number" || !Number.isInteger(value.itemCount) || value.itemCount < 0) {
    return false;
  }
  const kdf = value.kdf;
  const cipher = value.cipher;
  if (!isRecord(kdf) || !isRecord(cipher)) return false;

  if (kdf.name !== "PBKDF2" || kdf.hash !== "SHA-256") return false;
  if (
    typeof kdf.iterations !== "number" ||
    !Number.isInteger(kdf.iterations) ||
    kdf.iterations < MIN_ITERATIONS ||
    kdf.iterations > MAX_ITERATIONS
  ) {
    return false;
  }
  if (!isBase64Of(kdf.salt, SALT_BYTES)) return false;
  if (cipher.name !== "AES-GCM" || !isBase64Of(cipher.iv, IV_BYTES)) return false;
  if (typeof value.payload !== "string" || value.payload.length === 0) return false;

  try {
    return base64ToBytes(value.payload).length > IV_BYTES;
  } catch {
    return false;
  }
}

/**
 * Encrypts a validated backup document locally. The returned envelope is
 * safe to download: it contains no plaintext record content.
 */
export async function encryptBackup(
  document: BackupDocument,
  password: string
): Promise<EncryptedBackup> {
  assertPassword(password);
  const validation = validateBackupDocument(document);
  if (!validation.ok) throw new Error(validation.reason);

  const plaintext = new TextEncoder().encode(JSON.stringify(document));
  if (plaintext.byteLength > MAX_PAYLOAD_BYTES) {
    throw new Error("O backup é grande demais para ser criptografado neste dispositivo.");
  }

  const salt = randomBytes(SALT_BYTES);
  const iv = randomBytes(IV_BYTES);
  const key = await deriveKey(password, salt, PBKDF2_ITERATIONS);
  const ciphertext = await getSubtle().encrypt(
    { name: "AES-GCM", iv: iv as BufferSource },
    key,
    plaintext
  );

  return {
    format: BACKUP_FORMAT,
    version: BACKUP_VERSION,
    exportedAt: document.exportedAt,
    itemCount: document.items.length,
    kdf: {
      name: "PBKDF2",
      hash: "SHA-256",
      iterations: PBKDF2_ITERATIONS,
      salt: bytesToBase64(salt),
    },
    cipher: { name: "AES-GCM", iv: bytesToBase64(iv) },
    payload: bytesToBase64(new Uint8Array(ciphertext)),
  };
}

/**
 * Decrypts and fully validates an envelope. Wrong passwords and tampered
 * payloads throw a single warm message instead of leaking crypto details.
 */
export async function decryptBackup(envelope: unknown, password: string): Promise<BackupDocument> {
  if (!validateEncryptedBackup(envelope)) {
    throw new Error("Arquivo de backup inválido ou incompatível.");
  }
  assertPassword(password);

  const salt = base64ToBytes(envelope.kdf.salt);
  const iv = base64ToBytes(envelope.cipher.iv);
  const ciphertext = base64ToBytes(envelope.payload);
  const key = await deriveKey(password, salt, envelope.kdf.iterations);

  let plaintext: ArrayBuffer;
  try {
    plaintext = await getSubtle().decrypt(
      { name: "AES-GCM", iv: iv as BufferSource },
      key,
      ciphertext as BufferSource
    );
  } catch {
    throw new Error("Não foi possível decriptar. Verifique a senha e o arquivo.");
  }

  let parsed: unknown;
  try {
    parsed = JSON.parse(new TextDecoder().decode(plaintext));
  } catch {
    throw new Error("O conteúdo decriptado não é um backup válido.");
  }

  if (!isBackupDocument(parsed)) {
    throw new Error("O conteúdo decriptado não é um backup válido.");
  }

  return parsed;
}
