import { describe, expect, it } from "vitest";
import {
  BACKUP_FORMAT,
  MIN_PASSWORD_LENGTH,
  buildBackupDocument,
  buildPreferencesInput,
  decryptBackup,
  encryptBackup,
  isTrashed,
  markTrashed,
  parsePrivacyPreferences,
  partitionTrashed,
  restoreTrashed,
  validateBackupDocument,
  validateEncryptedBackup,
  type BackupItem,
  type PrivacyItem,
} from "../PrivacyLogic";

const NOW = "2026-12-16T12:00:00.000Z";

function record(partial: Partial<BackupItem> & Pick<BackupItem, "id" | "kind" | "title">): BackupItem {
  return {
    body: "",
    memberId: null,
    date: null,
    extra: {},
    createdAt: NOW,
    updatedAt: NOW,
    ...partial,
  };
}

function privacyItem(partial: Partial<PrivacyItem> & Pick<PrivacyItem, "id">): PrivacyItem {
  return {
    kind: "preferences",
    title: "Preferências",
    body: "",
    extra: {},
    ...partial,
  };
}

describe("privacy preferences", () => {
  it("defaults both switches to off", () => {
    expect(parsePrivacyPreferences([])).toEqual({ lowStim: false, noPressure: false });
  });

  it("only trusts real booleans from extra", () => {
    const items = [
      privacyItem({ id: "p1", extra: { lowStim: true, noPressure: "true" } }),
    ];
    expect(parsePrivacyPreferences(items)).toEqual({ lowStim: true, noPressure: false });
  });

  it("builds an update that preserves other extra keys", () => {
    const existing = privacyItem({ id: "p1", extra: { theme: "calmo", lowStim: false } });
    expect(buildPreferencesInput(existing, { lowStim: true, noPressure: true })).toEqual({
      kind: "preferences",
      title: "Preferências",
      body: "",
      extra: { theme: "calmo", lowStim: true, noPressure: true },
    });
    expect(buildPreferencesInput(null, { lowStim: true, noPressure: false })).toEqual({
      kind: "preferences",
      title: "Preferências",
      body: "",
      extra: { lowStim: true, noPressure: false },
    });
  });
});

describe("reversible trash", () => {
  it("marks a record without losing previous extra data", () => {
    const item = record({ id: "1", kind: "note", title: "Lembrete", extra: { pinned: true } });
    const trashed = markTrashed(item, NOW);
    expect(trashed.extra).toEqual({ pinned: true, trashedAt: NOW });
    expect(isTrashed(trashed)).toBe(true);
  });

  it("restores a record and drops only the trash marker", () => {
    const restored = restoreTrashed(markTrashed(record({ id: "1", kind: "note", title: "Lembrete" }), NOW));
    expect(isTrashed(restored)).toBe(false);
    expect(restored.extra).toEqual({});
  });

  it("ignores non ISO trash markers", () => {
    expect(isTrashed(record({ id: "1", kind: "note", title: "x", extra: { trashedAt: 42 } }))).toBe(false);
  });

  it("partitions active and trashed records in order", () => {
    const active = record({ id: "1", kind: "note", title: "Ativo" });
    const trashed = markTrashed(record({ id: "2", kind: "note", title: "Lixeira" }), NOW);
    const result = partitionTrashed([active, trashed]);
    expect(result.active.map((entry) => entry.id)).toEqual(["1"]);
    expect(result.trashed.map((entry) => entry.id)).toEqual(["2"]);
  });
});

describe("backup document", () => {
  it("validates a well-formed document", () => {
    const doc = buildBackupDocument([record({ id: "1", kind: "phrase", title: "Estou aqui" })], NOW);
    expect(doc.format).toBe(BACKUP_FORMAT);
    expect(doc.version).toBe(1);
    expect(doc.exportedAt).toBe(NOW);
    expect(validateBackupDocument(doc)).toEqual({ ok: true });
  });

  it("rejects foreign shapes", () => {
    expect(validateBackupDocument({ format: "outro", version: 1, exportedAt: NOW, items: [] }).ok).toBe(false);
    expect(validateBackupDocument({ ...buildBackupDocument([], NOW), version: 2 }).ok).toBe(false);
    expect(
      validateBackupDocument({ ...buildBackupDocument([], NOW), items: [{ id: 1 }] }).ok
    ).toBe(false);
  });
});

describe("encrypted backup (AES-GCM + PBKDF2)", () => {
  const doc = buildBackupDocument(
    [
      record({ id: "1", kind: "phrase", title: "Estou aqui", body: "Frase privada" }),
      record({ id: "2", kind: "comfort", title: "Playlist", body: "https://exemplo.com" }),
    ],
    NOW
  );

  it("round-trips with the right password", async () => {
    const envelope = await encryptBackup(doc, "senha-segura-1");
    expect(validateEncryptedBackup(envelope)).toBe(true);
    expect(envelope.format).toBe(BACKUP_FORMAT);
    expect(envelope.itemCount).toBe(2);
    expect(envelope.kdf.name).toBe("PBKDF2");
    expect(envelope.kdf.hash).toBe("SHA-256");
    expect(envelope.kdf.iterations).toBeGreaterThanOrEqual(210_000);
    expect(envelope.cipher.name).toBe("AES-GCM");

    const decrypted = await decryptBackup(envelope, "senha-segura-1");
    expect(decrypted.exportedAt).toBe(NOW);
    expect(decrypted.items.map((entry) => entry.title)).toEqual(["Estou aqui", "Playlist"]);
    expect(decrypted.items[0]?.body).toBe("Frase privada");
  });

  it("never leaves plaintext titles in the envelope", async () => {
    const envelope = await encryptBackup(doc, "senha-segura-1");
    const serialized = JSON.stringify(envelope);
    expect(serialized).not.toContain("Estou aqui");
    expect(serialized).not.toContain("Frase privada");
  });

  it("fails with the wrong password", async () => {
    const envelope = await encryptBackup(doc, "senha-segura-1");
    await expect(decryptBackup(envelope, "senha-errada-9")).rejects.toThrow(/senha|chave|decript/i);
  });

  it("fails when the payload is tampered with", async () => {
    const envelope = await encryptBackup(doc, "senha-segura-1");
    const payload = envelope.payload;
    const flipped = payload.slice(0, -4) + (payload.endsWith("A") ? "BBBB" : "AAAA");
    await expect(decryptBackup({ ...envelope, payload: flipped }, "senha-segura-1")).rejects.toThrow();
  });

  it("rejects short passwords and malformed envelopes", async () => {
    await expect(encryptBackup(doc, "123")).rejects.toThrow(String(MIN_PASSWORD_LENGTH));
    await expect(decryptBackup({ format: "x" }, "senha-segura-1")).rejects.toThrow();
    await expect(decryptBackup(await encryptBackup(doc, "senha-segura-1"), "senha-segura-1")).resolves.toBeTruthy();
  });
});

it("bounds the UTF-8 payload before creating an unreadable base64 backup", async () => {
  const backup = buildBackupDocument([record({id:"m", kind:"diary", title:"Dia", body:"🌺".repeat(2300000)})]);
  await expect(encryptBackup(backup, "my-long-test-password")).rejects.toThrow(/grande demais/);
});
