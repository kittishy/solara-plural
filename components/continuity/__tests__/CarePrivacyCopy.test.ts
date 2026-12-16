import { describe, expect, it } from "vitest";
import { CONTINUITY_KINDS } from "@/lib/continuity/types";
import { careMessages, sensoryLabel } from "../CareCopy";
import { privacyMessages, recordKind, backupSummary, backupIssue, BackupIssue } from "../PrivacyCopy";
import { buildBackupDocument, encryptBackup, decryptBackup } from "../PrivacyLogic";

describe("Care and Privacy translations", () => {
  it("covers all kinds, sensory controls, and languages", () => {
    for (const locale of ["pt-BR", "en", "es"] as const) {
      for (const row of [...Object.values(careMessages), ...Object.values(privacyMessages)]) {
        expect(row[locale].trim()).not.toBe("");
      }
      for (const kind of CONTINUITY_KINDS) {
        expect(recordKind(kind, locale)).not.toBe(recordKind("__proto__", locale));
      }
      expect(sensoryLabel("My tag 🌙", locale)).toBe("My tag 🌙");
    }
    expect(sensoryLabel("Luz baixa","en")).toBe("Dim light");
    expect(sensoryLabel("Luz baixa","es")).toBe("Luz tenue");
    expect(recordKind("preferences","es")).toBe("Preferencias");
  });

  it("handles plural forms, local number separators and unmodified file names", () => {
    expect(backupSummary(1,"$&.json","en")).toBe("1 record in $&.json");
    expect(backupSummary(2,"f.json","es")).toBe("2 registros en f.json");
    expect(backupSummary(2345,"teste.json","pt-BR")).toBe("2.345 registros em teste.json");
  });

  it("reports translated backup errors without exposing sensitive platform messages", async () => {
    const backup = buildBackupDocument([]);
    const envelope = await encryptBackup(backup,"your password");
    const error = await decryptBackup(envelope,"other password").catch((reason: unknown) => reason);
    expect(error).toBeInstanceOf(BackupIssue);
    expect(privacyMessages[backupIssue(error,"importFailed")].es).toMatch(/contraseña/);
    expect(backupIssue(new Error("secret payload"),"importFailed")).toBe("importFailed");
    expect(backupIssue(new Error("local file path"),"exportFailed")).toBe("exportFailed");
  });
});
