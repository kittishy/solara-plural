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

const KIND_LABELS: Record<string, string> = {
  comfort: "Conforto",
  phrase: "Frase",
  orientation: "Orientação",
  sensory: "Sensorial",
  note: "Nota",
  front: "Frente",
  preferences: "Preferências",
};

function describeKind(kind: string): string {
  return KIND_LABELS[kind] ?? "Registro";
}

function summarizeKinds(document: BackupDocument): Array<{ kind: string; count: number }> {
  const counts = new Map<string, number>();
  for (const item of document.items) {
    counts.set(item.kind, (counts.get(item.kind) ?? 0) + 1);
  }
  return Array.from(counts.entries()).map(([kind, count]) => ({ kind, count }));
}

export default function Privacy({ items, create, update, remove }: PanelProps) {
  const preferenceRecord = items.find((item) => item.kind === PREFERENCES_KIND) ?? null;
  const persistedPreferences = parsePrivacyPreferences(items);
  const [prefsDraft, setPrefsDraft] = React.useState<PrivacyPreferences | null>(null);
  const preferences = prefsDraft ?? persistedPreferences;
  const [savingPrefs, setSavingPrefs] = React.useState(false);
  const [prefsError, setPrefsError] = React.useState<string | null>(null);
  const [prefsSaved, setPrefsSaved] = React.useState(false);

  const [hidden, setHidden] = React.useState(false);
  const hideTriggerRef = React.useRef<HTMLButtonElement>(null);
  const wasHidden = React.useRef(false);

  const [trashError, setTrashError] = React.useState<string | null>(null);
  const [trashPendingId, setTrashPendingId] = React.useState<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = React.useState<string | null>(null);

  const [password, setPassword] = React.useState("");
  const [confirmPassword, setConfirmPassword] = React.useState("");
  const [exporting, setExporting] = React.useState(false);
  const [exportError, setExportError] = React.useState<string | null>(null);
  const [exportNotice, setExportNotice] = React.useState<string | null>(null);

  const [importPassword, setImportPassword] = React.useState("");
  const [importing, setImporting] = React.useState(false);
  const [importError, setImportError] = React.useState<string | null>(null);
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
        await create(input);
      }
      setPrefsSaved(true);
    } catch {
      setPrefsDraft(null);
      setPrefsError("Não foi possível salvar a preferência agora.");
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
      setTrashError("Não foi possível mover para a lixeira agora.");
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
      setTrashError("Não foi possível restaurar agora.");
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
      setTrashError("Não foi possível apagar agora.");
    } finally {
      setTrashPendingId(null);
    }
  };

  const handleExport = async () => {
    setExportError(null);
    setExportNotice(null);
    if (password.length < MIN_PASSWORD_LENGTH) {
      setExportError(`Use uma senha com pelo menos ${MIN_PASSWORD_LENGTH} caracteres.`);
      return;
    }
    if (password !== confirmPassword) {
      setExportError("As duas senhas precisam ser iguais.");
      return;
    }

    setExporting(true);
    try {
      const backupDoc = buildBackupDocument(trashable);
      const envelope = await encryptBackup(backupDoc, password);
      const blob = new Blob([JSON.stringify(envelope, null, 2)], { type: "application/json" });
      if (blob.size > MAX_BACKUP_BYTES) throw new Error("O backup é grande demais para este aparelho.");
      const url = URL.createObjectURL(blob);
      const anchor = window.document.createElement("a");
      anchor.href = url;
      anchor.download = `solara-continuidade-${backupDoc.exportedAt.slice(0, 10)}.solara.json`;
      window.document.body.appendChild(anchor);
      anchor.click();
      anchor.remove();
      URL.revokeObjectURL(url);
      setPassword("");
      setConfirmPassword("");
      setExportNotice(
        "Backup criptografado baixado. Guarde a senha: sem ela não há como recuperar o conteúdo."
      );
    } catch (error) {
      setExportError(
        error instanceof Error ? error.message : "Não foi possível gerar o backup agora."
      );
    } finally {
      setExporting(false);
    }
  };

  const handleImportFile = async (file: File | null) => {
    if (!file) return;
    setImportError(null);
    setPreview(null);
    if (file.size > MAX_BACKUP_BYTES) {
      setImportError("Este arquivo é grande demais para uma prévia neste aparelho.");
      return;
    }

    setImporting(true);
    try {
      const text = await file.text();
      let parsed: unknown;
      try {
        parsed = JSON.parse(text);
      } catch {
        throw new Error("O arquivo não é um JSON válido.");
      }
      if (!validateEncryptedBackup(parsed)) {
        throw new Error("Este arquivo não é um backup criptografado do Solara.");
      }
      if (importPassword.length < MIN_PASSWORD_LENGTH) {
        throw new Error(`Digite a senha do arquivo (mínimo ${MIN_PASSWORD_LENGTH} caracteres).`);
      }
      const decrypted = await decryptBackup(parsed, importPassword);
      setPreview({ document: decrypted, fileName: file.name });
      setImportPassword("");
    } catch (error) {
      setImportError(
        error instanceof Error ? error.message : "Não foi possível validar o arquivo."
      );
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
            Privacidade
          </h1>
          <p className={styles.subtitle}>
            Preferências, tela discreta, lixeira reversível e backup criptografado no aparelho.
          </p>
        </div>
      </header>

      <section className={styles.card} aria-labelledby="privacy-prefs-title">
        <h2 id="privacy-prefs-title" className={styles.cardTitle}>
          Preferências
        </h2>
        <p className={styles.cardHint}>
          Ficam salvas no seu sistema e orientam como o app se apresenta.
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
            <span className={styles.switchLabel}>Baixo estímulo</span>
            <span className={styles.switchDescription}>
              Menos movimento, menos cor, mais silêncio visual.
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
            <span className={styles.switchLabel}>Sem pressão</span>
            <span className={styles.switchDescription}>
              Esconde as contagens na tela Hoje.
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
            {prefsError}
          </p>
        )}
        {prefsSaved && !prefsError && (
          <p className={styles.status} role="status">
            <Check size={15} aria-hidden /> Preferência salva.
          </p>
        )}
      </section>

      <section className={styles.card} aria-labelledby="privacy-discreet-title">
        <h2 id="privacy-discreet-title" className={styles.cardTitle}>
          Tela discreta
        </h2>
        <p className={styles.cardHint}>
          Cobre o conteúdo na hora, sem animação e sem mostrar nada sensível.
        </p>
        <button
          ref={hideTriggerRef}
          type="button"
          className={styles.secondaryButton}
          onClick={() => setHidden(true)}
        >
          <EyeOff size={18} aria-hidden /> Ocultar tela agora
        </button>
      </section>

      <section className={styles.card} aria-labelledby="privacy-trash-title">
        <h2 id="privacy-trash-title" className={styles.cardTitle}>
          Lixeira reversível
        </h2>
        <p className={styles.cardHint}>
          A lixeira marca o registro e pode restaurá-lo. Apagar de vez é uma segunda escolha.
        </p>

        {trashError && (
          <p className={styles.error} role="alert">
            {trashError}
          </p>
        )}

        {trashable.length > 0 && (
          <>
            <p className={styles.listLabel}>Registros ativos</p>
            <ul className={styles.recordList}>
              {trashable.map((item) => (
                <li key={item.id} className={styles.recordRow}>
                  <span className={styles.recordText}>
                    <span className={styles.recordTitle}>{item.title || "Sem título"}</span>
                    <span className={styles.recordKind}>{describeKind(item.kind)}</span>
                  </span>
                  <button
                    type="button"
                    className={styles.iconButton}
                    aria-label={`Mover ${item.title || "registro"} para a lixeira`}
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
          <p className={styles.emptyText}>Nada na lixeira agora.</p>
        ) : (
          <>
            <p className={styles.listLabel}>Na lixeira</p>
            <ul className={styles.recordList}>
              {trashed.map((item) => (
                <li key={item.id} className={styles.recordRow}>
                  <span className={styles.recordText}>
                    <span className={styles.recordTitle}>{item.title || "Sem título"}</span>
                    <span className={styles.recordKind}>{describeKind(item.kind)}</span>
                  </span>
                  <span className={styles.rowActions}>
                    <button
                      type="button"
                      className={styles.quietButton}
                      onClick={() => void handleRestore(item.id)}
                      disabled={trashPendingId === item.id}
                    >
                      <RotateCcw size={15} aria-hidden /> Restaurar
                    </button>
                    {confirmDeleteId === item.id ? (
                      <>
                        <button
                          type="button"
                          className={styles.dangerButton}
                          onClick={() => void handleDeleteForever(item.id)}
                          disabled={trashPendingId === item.id}
                        >
                          Apagar
                        </button>
                        <button
                          type="button"
                          className={styles.quietButton}
                          onClick={() => setConfirmDeleteId(null)}
                        >
                          Cancelar
                        </button>
                      </>
                    ) : (
                      <button
                        type="button"
                        className={styles.iconButton}
                        aria-label={`Apagar ${item.title || "registro"} de vez`}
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
          Backup criptografado
        </h2>
        <p className={styles.cardHint}>
          Gerado no seu aparelho com AES-GCM e PBKDF2-SHA-256. Nada é enviado para servidores.
        </p>

        <div className={styles.backupGroup}>
          <h3 className={styles.groupTitle}>
            <FileLock2 size={16} aria-hidden /> Exportar
          </h3>
          <label className={styles.label} htmlFor="privacy-export-password">
            Senha do backup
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
            Repetir senha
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
            <KeyRound size={14} aria-hidden /> Sem a senha não há recuperação. Anote em um lugar seguro.
          </p>
          <button
            type="button"
            className={styles.secondaryButton}
            onClick={() => void handleExport()}
            disabled={exporting}
          >
            <Download size={18} aria-hidden /> {exporting ? "Criptografando…" : "Baixar backup"}
          </button>
          {exportError && (
            <p className={styles.error} role="alert">
              {exportError}
            </p>
          )}
          {exportNotice && !exportError && (
            <p className={styles.status} role="status">
              <Check size={15} aria-hidden /> {exportNotice}
            </p>
          )}
        </div>

        <div className={styles.backupGroup}>
          <h3 className={styles.groupTitle}>
            <Lock size={16} aria-hidden /> Prévia de um backup
          </h3>
          <p className={styles.hint}>
            Abre o arquivo, valida a senha e mostra o que há dentro. Nada é restaurado nem enviado.
          </p>
          <label className={styles.label} htmlFor="privacy-import-password">
            Senha do arquivo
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
            <Upload size={18} aria-hidden /> Escolher arquivo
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
              Validando e decriptando…
            </p>
          )}
          {importError && (
            <p className={styles.error} role="alert">
              {importError}
            </p>
          )}
          {preview && (
            <div className={styles.preview} role="status">
              <p className={styles.previewTitle}>Prévia validada</p>
              <p className={styles.previewText}>
                {preview.document.items.length} registro
                {preview.document.items.length === 1 ? "" : "s"} em {preview.fileName}
              </p>
              <p className={styles.previewText}>
                Exportado em {new Date(preview.document.exportedAt).toLocaleString("pt-BR")}
              </p>
              <ul className={styles.previewKinds}>
                {summarizeKinds(preview.document).map((entry) => (
                  <li key={entry.kind}>
                    {describeKind(entry.kind)}: {entry.count}
                  </li>
                ))}
              </ul>
              <p className={styles.hint}>
                Só prévia: nenhum registro foi restaurado ou enviado.
              </p>
              <button
                type="button"
                className={styles.quietButton}
                onClick={() => setPreview(null)}
              >
                Descartar prévia
              </button>
            </div>
          )}
        </div>
      </section>

      <p className={styles.footer}>
        Preferências e registros vivem apenas na API autenticada do seu sistema. Este painel não
        grava dados no navegador.
      </p>

      {hidden && (
        <div className={styles.discreetOverlay} role="dialog" aria-modal="true" aria-label="Tela oculta">
          <div className={styles.discreetCard}>
            <Pause size={20} aria-hidden className={styles.discreetIcon} />
            <p className={styles.discreetTitle}>Tela pausada</p>
            <button
              type="button"
              className={styles.discreetButton}
              onClick={() => setHidden(false)}
              autoFocus
            >
              Voltar
            </button>
          </div>
        </div>
      )}
    </section>
  );
}
