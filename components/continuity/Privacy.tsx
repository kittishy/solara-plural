"use client";

import * as React from "react";
import {
  Check,
  Download,
  EyeOff,
  FileLock2,
  KeyRound,
  Lock,
  Pause,
  RotateCcw,
  ShieldCheck,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import type { PanelProps } from "./types";
import {
  MIN_PASSWORD_LENGTH,
  MAX_BACKUP_BYTES,
  PREFERENCES_KIND,
  buildBackupDocument,
  buildPreferencesInput,
  decryptBackup,
  encryptBackup,
  markTrashed,
  parsePrivacyPreferences,
  partitionTrashed,
  restoreTrashed,
  validateEncryptedBackup,
  type BackupDocument,
  type PrivacyPreferences,
} from "./PrivacyLogic";
import styles from "./Privacy.module.css";

import { useLanguage } from "@/components/providers/LanguageProvider";
import { displayTitle, todayCopy } from "./today-i18n";
import {
  BackupIssue, backupIssue, backupSummary, privacyMessages, recordKind, type PrivacyMessage,
} from "./PrivacyCopy";

function summarizeKinds(document: BackupDocument): Array<{ kind: string; count: number }> {
  const counts = new Map<string, number>();
  for (const item of document.items) {
    counts.set(item.kind, (counts.get(item.kind) ?? 0) + 1);
  }
  return Array.from(counts.entries()).map(([kind, count]) => ({ kind, count }));
}

export default function Privacy({ items, create, update, remove }: PanelProps) {
  const { language } = useLanguage();
  const text = (key: PrivacyMessage) => privacyMessages[key][language].replace("{min}", String(MIN_PASSWORD_LENGTH));
  const title = (item: PanelProps["items"][number]) => displayTitle(item, language) || text("untitled");
  const preferenceRecord = items.find((item) => item.kind === PREFERENCES_KIND) ?? null;
  const persistedPreferences = parsePrivacyPreferences(items);
  const [prefsDraft, setPrefsDraft] = React.useState<PrivacyPreferences | null>(null);
  const preferences = prefsDraft ?? persistedPreferences;
  const [savingPrefs, setSavingPrefs] = React.useState(false);
  const [prefsError, setPrefsError] = React.useState<PrivacyMessage | null>(null);
  const [prefsSaved, setPrefsSaved] = React.useState(false);

  const [hidden, setHidden] = React.useState(false);
  const hideTriggerRef = React.useRef<HTMLButtonElement>(null);
  const wasHidden = React.useRef(false);

  const [trashError, setTrashError] = React.useState<PrivacyMessage | null>(null);
  const [trashPendingId, setTrashPendingId] = React.useState<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = React.useState<string | null>(null);

  const [password, setPassword] = React.useState("");
  const [confirmPassword, setConfirmPassword] = React.useState("");
  const [exporting, setExporting] = React.useState(false);
  const [exportError, setExportError] = React.useState<PrivacyMessage | null>(null);
  const [exportNotice, setExportNotice] = React.useState<PrivacyMessage | null>(null);

  const [importPassword, setImportPassword] = React.useState("");
  const [importing, setImporting] = React.useState(false);
  const [importError, setImportError] = React.useState<PrivacyMessage | null>(null);
  const [preview, setPreview] = React.useState<{ document: BackupDocument; fileName: string } | null>(
    null
  );

  const { active, trashed } = partitionTrashed(items);
  const trashable = active.filter((item) => item.kind !== PREFERENCES_KIND);

  React.useEffect(() => {
    if (hidden) {
      wasHidden.current = true;
      const onKeyDown = (event: KeyboardEvent) => {
        if (event.key === "Escape") setHidden(false);
      };
      window.addEventListener("keydown", onKeyDown);
      return () => window.removeEventListener("keydown", onKeyDown);
    }
    if (wasHidden.current) {
      wasHidden.current = false;
      hideTriggerRef.current?.focus();
    }
    return undefined;
  }, [hidden]);

  const togglePreference = async (key: keyof PrivacyPreferences) => {
    if (savingPrefs) return;
    const next: PrivacyPreferences = { ...preferences, [key]: !preferences[key] };
    setPrefsDraft(next);
    setSavingPrefs(true);
    setPrefsError(null);
    setPrefsSaved(false);
    try {
      const input = buildPreferencesInput(preferenceRecord, next);
      if (preferenceRecord) {
        await update(preferenceRecord.id, input);
      } else {
        await create({ ...input, extra: { ...input.extra, generatedTitle: PREFERENCES_KIND } });
      }
      setPrefsSaved(true);
    } catch {
      setPrefsDraft(null);
      setPrefsError("prefsFailed");
    } finally {
      setSavingPrefs(false);
    }
  };

  const handleTrash = async (id: string) => {
    const item = items.find((entry) => entry.id === id);
    if (!item) return;
    setTrashPendingId(id);
    setTrashError(null);
    try {
      await update(id, { extra: markTrashed(item).extra });
    } catch {
      setTrashError("trashFailed");
    } finally {
      setTrashPendingId(null);
    }
  };

  const handleRestore = async (id: string) => {
    const item = items.find((entry) => entry.id === id);
    if (!item) return;
    setTrashPendingId(id);
    setTrashError(null);
    try {
      await update(id, { extra: restoreTrashed(item).extra });
    } catch {
      setTrashError("restoreFailed");
    } finally {
      setTrashPendingId(null);
    }
  };

  const handleDeleteForever = async (id: string) => {
    setTrashPendingId(id);
    setTrashError(null);
    try {
      await remove(id);
      setConfirmDeleteId(null);
    } catch {
      setTrashError("deleteFailed");
    } finally {
      setTrashPendingId(null);
    }
  };

  const handleExport = async () => {
    setExportError(null);
    setExportNotice(null);
    if (password.length < MIN_PASSWORD_LENGTH) {
      setExportError("shortPassword");
      return;
    }
    if (password !== confirmPassword) {
      setExportError("passwordMismatch");
      return;
    }

    setExporting(true);
    try {
      const backupDoc = buildBackupDocument(trashable);
      const envelope = await encryptBackup(backupDoc, password);
      const blob = new Blob([JSON.stringify(envelope, null, 2)], { type: "application/json" });
      if (blob.size > MAX_BACKUP_BYTES) throw new BackupIssue("backupLarge");
      const url = URL.createObjectURL(blob);
      const anchor = window.document.createElement("a");
      anchor.href = url;
      anchor.download = `solara-${todayCopy[language].continuity.toLocaleLowerCase(language)}-${backupDoc.exportedAt.slice(0, 10)}.solara.json`;
      window.document.body.appendChild(anchor);
      anchor.click();
      anchor.remove();
      URL.revokeObjectURL(url);
      setPassword("");
      setConfirmPassword("");
      setExportNotice("downloaded");
    } catch (error) {
      setExportError(backupIssue(error, "exportFailed"));
    } finally {
      setExporting(false);
    }
  };

  const handleImportFile = async (file: File | null) => {
    if (!file) return;
    setImportError(null);
    setPreview(null);
    if (file.size > MAX_BACKUP_BYTES) {
      setImportError("previewLarge");
      return;
    }

    setImporting(true);
    try {
      const json = await file.text();
      let parsed: unknown;
      try {
        parsed = JSON.parse(json);
      } catch {
        throw new BackupIssue("invalidJson");
      }
      if (!validateEncryptedBackup(parsed)) {
        throw new BackupIssue("invalidEnvelope");
      }
      if (importPassword.length < MIN_PASSWORD_LENGTH) {
        throw new BackupIssue("shortFilePassword", MIN_PASSWORD_LENGTH);
      }
      const decrypted = await decryptBackup(parsed, importPassword);
      setPreview({ document: decrypted, fileName: file.name });
      setImportPassword("");
    } catch (error) {
      setImportError(backupIssue(error, "importFailed"));
    } finally {
      setImporting(false);
    }
  };

  return (
    <section className={styles.root} aria-labelledby="privacy-title">
      <header className={styles.header}>
        <span className={styles.headerIcon} aria-hidden>
          <ShieldCheck size={22} strokeWidth={1.7} />
        </span>
        <div>
          <h1 id="privacy-title" className={styles.title}>
            {text("title")}
          </h1>
          <p className={styles.subtitle}>
            {text("subtitle")}
          </p>
        </div>
      </header>

      <section className={styles.card} aria-labelledby="privacy-prefs-title">
        <h2 id="privacy-prefs-title" className={styles.cardTitle}>
          {text("preferences")}
        </h2>
        <p className={styles.cardHint}>
          {text("prefsHint")}
        </p>

        <button
          type="button"
          role="switch"
          aria-checked={preferences.lowStim}
          className={styles.switchRow}
          onClick={() => void togglePreference("lowStim")}
          disabled={savingPrefs}
        >
          <span className={styles.switchText}>
            <span className={styles.switchLabel}>{text("lowStim")}</span>
            <span className={styles.switchDescription}>
              {text("lowStimHint")}
            </span>
          </span>
          <span
            className={
              preferences.lowStim ? `${styles.switchTrack} ${styles.switchOn}` : styles.switchTrack
            }
            aria-hidden
          >
            <span className={styles.switchThumb} />
          </span>
        </button>

        <button
          type="button"
          role="switch"
          aria-checked={preferences.noPressure}
          className={styles.switchRow}
          onClick={() => void togglePreference("noPressure")}
          disabled={savingPrefs}
        >
          <span className={styles.switchText}>
            <span className={styles.switchLabel}>{text("noPressure")}</span>
            <span className={styles.switchDescription}>
              {text("noPressureHint")}
            </span>
          </span>
          <span
            className={
              preferences.noPressure ? `${styles.switchTrack} ${styles.switchOn}` : styles.switchTrack
            }
            aria-hidden
          >
            <span className={styles.switchThumb} />
          </span>
        </button>

        {prefsError && (
          <p className={styles.error} role="alert">
            {text(prefsError)}
          </p>
        )}
        {prefsSaved && !prefsError && (
          <p className={styles.status} role="status">
            <Check size={15} aria-hidden /> {text("saved")}
          </p>
        )}
      </section>

      <section className={styles.card} aria-labelledby="privacy-discreet-title">
        <h2 id="privacy-discreet-title" className={styles.cardTitle}>
          {text("discreet")}
        </h2>
        <p className={styles.cardHint}>
          {text("discreetHint")}
        </p>
        <button
          ref={hideTriggerRef}
          type="button"
          className={styles.secondaryButton}
          onClick={() => setHidden(true)}
        >
          <EyeOff size={18} aria-hidden /> {text("hide")}
        </button>
      </section>

      <section className={styles.card} aria-labelledby="privacy-trash-title">
        <h2 id="privacy-trash-title" className={styles.cardTitle}>
          {text("trash")}
        </h2>
        <p className={styles.cardHint}>
          {text("trashHint")}
        </p>

        {trashError && (
          <p className={styles.error} role="alert">
            {text(trashError)}
          </p>
        )}

        {trashable.length > 0 && (
          <>
            <p className={styles.listLabel}>{text("active")}</p>
            <ul className={styles.recordList}>
              {trashable.map((item) => (
                <li key={item.id} className={styles.recordRow}>
                  <span className={styles.recordText}>
                    <span className={styles.recordTitle}>{title(item)}</span>
                    <span className={styles.recordKind}>{recordKind(item.kind, language)}</span>
                  </span>
                  <button
                    type="button"
                    className={styles.iconButton}
                    aria-label={text("moveLabel").replace("{name}", () => title(item))}
                    onClick={() => void handleTrash(item.id)}
                    disabled={trashPendingId === item.id}
                  >
                    <Trash2 size={17} aria-hidden />
                  </button>
                </li>
              ))}
            </ul>
          </>
        )}

        {trashed.length === 0 ? (
          <p className={styles.emptyText}>{text("trashEmpty")}</p>
        ) : (
          <>
            <p className={styles.listLabel}>{text("inTrash")}</p>
            <ul className={styles.recordList}>
              {trashed.map((item) => (
                <li key={item.id} className={styles.recordRow}>
                  <span className={styles.recordText}>
                    <span className={styles.recordTitle}>{title(item)}</span>
                    <span className={styles.recordKind}>{recordKind(item.kind, language)}</span>
                  </span>
                  <span className={styles.rowActions}>
                    <button
                      type="button"
                      className={styles.quietButton}
                      onClick={() => void handleRestore(item.id)}
                      disabled={trashPendingId === item.id}
                    >
                      <RotateCcw size={15} aria-hidden /> {text("restore")}
                    </button>
                    {confirmDeleteId === item.id ? (
                      <>
                        <button
                          type="button"
                          className={styles.dangerButton}
                          onClick={() => void handleDeleteForever(item.id)}
                          disabled={trashPendingId === item.id}
                        >
                          {text("delete")}
                        </button>
                        <button
                          type="button"
                          className={styles.quietButton}
                          onClick={() => setConfirmDeleteId(null)}
                        >
                          {text("cancel")}
                        </button>
                      </>
                    ) : (
                      <button
                        type="button"
                        className={styles.iconButton}
                        aria-label={text("deleteLabel").replace("{name}", () => title(item))}
                        onClick={() => setConfirmDeleteId(item.id)}
                      >
                        <X size={17} aria-hidden />
                      </button>
                    )}
                  </span>
                </li>
              ))}
            </ul>
          </>
        )}
      </section>

      <section className={styles.card} aria-labelledby="privacy-backup-title">
        <h2 id="privacy-backup-title" className={styles.cardTitle}>
          {text("backup")}
        </h2>
        <p className={styles.cardHint}>
          {text("backupHint")}
        </p>

        <div className={styles.backupGroup}>
          <h3 className={styles.groupTitle}>
            <FileLock2 size={16} aria-hidden /> {text("exportTitle")}
          </h3>
          <label className={styles.label} htmlFor="privacy-export-password">
            {text("backupPassword")}
          </label>
          <input
            id="privacy-export-password"
            className={styles.input}
            type="password"
            value={password}
            minLength={MIN_PASSWORD_LENGTH}
            maxLength={128}
            autoComplete="new-password"
            onChange={(event) => setPassword(event.target.value)}
          />
          <label className={styles.label} htmlFor="privacy-export-confirm">
            {text("repeatPassword")}
          </label>
          <input
            id="privacy-export-confirm"
            className={styles.input}
            type="password"
            value={confirmPassword}
            minLength={MIN_PASSWORD_LENGTH}
            maxLength={128}
            autoComplete="new-password"
            onChange={(event) => setConfirmPassword(event.target.value)}
          />
          <p className={styles.hint}>
            <KeyRound size={14} aria-hidden /> {text("passwordHint")}
          </p>
          <button
            type="button"
            className={styles.secondaryButton}
            onClick={() => void handleExport()}
            disabled={exporting}
          >
            <Download size={18} aria-hidden /> {exporting ? text("encrypting") : text("download")}
          </button>
          {exportError && (
            <p className={styles.error} role="alert">
              {text(exportError)}
            </p>
          )}
          {exportNotice && !exportError && (
            <p className={styles.status} role="status">
              <Check size={15} aria-hidden /> {text(exportNotice)}
            </p>
          )}
        </div>

        <div className={styles.backupGroup}>
          <h3 className={styles.groupTitle}>
            <Lock size={16} aria-hidden /> {text("preview")}
          </h3>
          <p className={styles.hint}>
            {text("previewHint")}
          </p>
          <label className={styles.label} htmlFor="privacy-import-password">
            {text("filePassword")}
          </label>
          <input
            id="privacy-import-password"
            className={styles.input}
            type="password"
            value={importPassword}
            minLength={MIN_PASSWORD_LENGTH}
            maxLength={128}
            autoComplete="off"
            onChange={(event) => setImportPassword(event.target.value)}
          />
          <label className={styles.fileLabel}>
            <Upload size={18} aria-hidden /> {text("chooseFile")}
            <input
              className={styles.fileInput}
              type="file"
              accept=".json,application/json"
              onChange={(event) => {
                const file = event.target.files?.[0] ?? null;
                event.target.value = "";
                void handleImportFile(file);
              }}
            />
          </label>
          {importing && (
            <p className={styles.status} role="status">
              {text("decrypting")}
            </p>
          )}
          {importError && (
            <p className={styles.error} role="alert">
              {text(importError)}
            </p>
          )}
          {preview && (
            <div className={styles.preview} role="status">
              <p className={styles.previewTitle}>{text("validated")}</p>
              <p className={styles.previewText}>
                {backupSummary(preview.document.items.length, preview.fileName, language)}
              </p>
              <p className={styles.previewText}>
                {text("exported")} {new Date(preview.document.exportedAt).toLocaleString(language)}
              </p>
              <ul className={styles.previewKinds}>
                {summarizeKinds(preview.document).map((entry) => (
                  <li key={entry.kind}>
                    {recordKind(entry.kind, language)}: {entry.count.toLocaleString(language)}
                  </li>
                ))}
              </ul>
              <p className={styles.hint}>
                {text("previewOnly")}
              </p>
              <button
                type="button"
                className={styles.quietButton}
                onClick={() => setPreview(null)}
              >
                {text("discard")}
              </button>
            </div>
          )}
        </div>
      </section>

      <p className={styles.footer}>
        {text("footer")}
      </p>

      {hidden && (
        <div className={styles.discreetOverlay} role="dialog" aria-modal="true" aria-label={text("hidden")}>
          <div className={styles.discreetCard}>
            <Pause size={20} aria-hidden className={styles.discreetIcon} />
            <p className={styles.discreetTitle}>{text("paused")}</p>
            <button
              type="button"
              className={styles.discreetButton}
              onClick={() => setHidden(false)}
              autoFocus
            >
              {text("back")}
            </button>
          </div>
        </div>
      )}
    </section>
  );
}
