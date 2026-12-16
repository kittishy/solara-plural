"use client";

import * as React from "react";
import {
  Check,
  HeartHandshake,
  Link as LinkIcon,
  MessageCircle,
  Plus,
  Sparkles,
  Trash2,
  X,
} from "lucide-react";
import type { ItemInput, PanelProps } from "./types";
import {
  CARE_KINDS,
  CARE_KIND_LABELS,
  SENSORY_TAGS,
  groupByCareKind,
  normalizeComfortUrl,
  phraseItems,
  sensoryTagsFromExtra,
  settingValue,
  toggleTag,
  upsertSettingInput,
  type CareKind,
} from "./CareLogic";
import styles from "./Care.module.css";

const KIND_EMPTY: Record<CareKind, { title: string; description: string }> = {
  comfort: {
    title: "Nenhum link de conforto ainda",
    description: "Playlist, vídeo, som ou página que ajuda a acalmar. Nada abre sozinho.",
  },
  phrase: {
    title: "Nenhuma frase ainda",
    description: "Frases curtas para mostrar em tela cheia quando falar for difícil.",
  },
  orientation: {
    title: "Sem orientação registrada",
    description: "Um lembrete gentil de quem está na frente e do que ajuda agora.",
  },
  sensory: {
    title: "Sem preferências sensoriais",
    description: "Luz, som e toque: o que deixa o momento mais suportável.",
  },
};

export default function Care({ items, create, update, remove }: PanelProps) {
  const [activeKind, setActiveKind] = React.useState<CareKind>("comfort");
  const [titleDraft, setTitleDraft] = React.useState("");
  const [bodyDraft, setBodyDraft] = React.useState("");
  const [orientationDraft, setOrientationDraft] = React.useState<string | null>(null);
  const [sensoryDraft, setSensoryDraft] = React.useState<string | null>(null);
  const [tagsDraft, setTagsDraft] = React.useState<string[] | null>(null);
  const [pendingKey, setPendingKey] = React.useState<string | null>(null);
  const [error, setError] = React.useState<string | null>(null);
  const [savedKind, setSavedKind] = React.useState<CareKind | null>(null);
  const [confirmId, setConfirmId] = React.useState<string | null>(null);
  const [openPhrase, setOpenPhrase] = React.useState<string | null>(null);
  const closePhraseRef = React.useRef<HTMLButtonElement>(null);

  const grouped = groupByCareKind(items);
  const phrases = phraseItems(items);
  const orientationRecord = items.find((item) => item.kind === "orientation");
  const sensoryRecord = items.find((item) => item.kind === "sensory");
  const orientationValue = orientationDraft ?? settingValue(items, "orientation");
  const sensoryValue = sensoryDraft ?? settingValue(items, "sensory");
  const persistedTags = sensoryTagsFromExtra(sensoryRecord?.extra ?? {});
  const selectedTags = tagsDraft ?? persistedTags;
  const tagOptions = Array.from(new Set<string>([...SENSORY_TAGS, ...persistedTags]));

  React.useEffect(() => {
    if (openPhrase === null) return;
    closePhraseRef.current?.focus();
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpenPhrase(null);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [openPhrase]);

  const run = async (key: string, action: () => Promise<void>): Promise<boolean> => {
    setPendingKey(key);
    setError(null);
    setSavedKind(null);
    try {
      await action();
      return true;
    } catch {
      setError("Não foi possível salvar agora. Seus dados continuam seguros; tente de novo.");
      return false;
    } finally {
      setPendingKey(null);
    }
  };

  const switchKind = (kind: CareKind) => {
    setActiveKind(kind);
    setTitleDraft("");
    setBodyDraft("");
    setError(null);
    setSavedKind(null);
    setConfirmId(null);
  };

  const handleAddComfort = async (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const title = titleDraft.trim();
    if (!title) {
      setError("Dê um nome curto para esse link.");
      return;
    }
    const link = normalizeComfortUrl(bodyDraft);
    if (!link.ok) {
      setError(link.reason === "empty" ? "Cole o endereço do link." : "Use apenas links http ou https.");
      return;
    }
    const ok = await run("comfort-create", () => create({ kind: "comfort", title, body: link.url }));
    if (ok) {
      setTitleDraft("");
      setBodyDraft("");
      setSavedKind("comfort");
    }
  };

  const handleAddPhrase = async (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const title = titleDraft.trim();
    if (!title) {
      setError("Escreva a frase que quer mostrar.");
      return;
    }
    const ok = await run("phrase-create", () => create({ kind: "phrase", title }));
    if (ok) {
      setTitleDraft("");
      setSavedKind("phrase");
    }
  };

  const handleRemove = async (id: string) => {
    const ok = await run(`remove-${id}`, () => remove(id));
    if (ok) {
      setConfirmId(null);
      setSavedKind(null);
    }
  };

  const handleSaveSetting = async (kind: "orientation" | "sensory") => {
    const existing = kind === "orientation" ? orientationRecord : sensoryRecord;
    const value = kind === "orientation" ? orientationValue : sensoryValue;
    const input: ItemInput = upsertSettingInput(kind, value);
    if (kind === "sensory") {
      input.extra = { ...(existing?.extra ?? {}), tags: selectedTags };
    }
    const ok = await run(`setting-${kind}`, () =>
      existing ? update(existing.id, input) : create(input)
    );
    if (ok) {
      setOrientationDraft(null);
      setSensoryDraft(null);
      setTagsDraft(null);
      setSavedKind(kind);
    }
  };

  const renderRemoveAction = (id: string, label: string) =>
    confirmId === id ? (
      <span className={styles.confirmGroup}>
        <button
          type="button"
          className={styles.dangerButton}
          onClick={() => void handleRemove(id)}
          disabled={pendingKey === `remove-${id}`}
        >
          Remover
        </button>
        <button type="button" className={styles.quietButton} onClick={() => setConfirmId(null)}>
          Cancelar
        </button>
      </span>
    ) : (
      <button
        type="button"
        className={styles.iconButton}
        aria-label={`Remover ${label}`}
        onClick={() => setConfirmId(id)}
      >
        <Trash2 size={18} aria-hidden />
      </button>
    );

  return (
    <section className={styles.root} aria-labelledby="care-title">
      <header className={styles.header}>
        <span className={styles.headerIcon} aria-hidden>
          <HeartHandshake size={22} strokeWidth={1.7} />
        </span>
        <div>
          <h1 id="care-title" className={styles.title}>
            Cuidado
          </h1>
          <p className={styles.subtitle}>
            Conforto, frases e ajustes sensoriais. Nada carrega ou abre sozinho.
          </p>
        </div>
      </header>

      <div className={styles.tabs} role="tablist" aria-label="Categorias de cuidado">
        {CARE_KINDS.map((kind) => (
          <button
            key={kind}
            type="button"
            role="tab"
            id={`care-tab-${kind}`}
            aria-selected={activeKind === kind}
            aria-controls={`care-panel-${kind}`}
            className={styles.tab}
            onClick={() => switchKind(kind)}
          >
            {CARE_KIND_LABELS[kind]}
          </button>
        ))}
      </div>

      {error && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
      {savedKind && !error && (
        <p className={styles.status} role="status">
          <Check size={15} aria-hidden /> Salvo neste sistema.
        </p>
      )}

      <div
        className={styles.panel}
        role="tabpanel"
        id={`care-panel-${activeKind}`}
        aria-labelledby={`care-tab-${activeKind}`}
      >
        {activeKind === "comfort" && (
          <>
            {grouped.comfort.length === 0 ? (
              <div className={styles.empty}>
                <p className={styles.emptyTitle}>{KIND_EMPTY.comfort.title}</p>
                <p className={styles.emptyText}>{KIND_EMPTY.comfort.description}</p>
              </div>
            ) : (
              <ul className={styles.list}>
                {grouped.comfort.map((item) => {
                  const link = normalizeComfortUrl(item.body);
                  return (
                    <li key={item.id} className={styles.linkRow}>
                      {link.ok ? (
                        <a
                          className={styles.linkAnchor}
                          href={link.url}
                          target="_blank"
                          rel="noopener noreferrer"
                        >
                          <LinkIcon size={18} aria-hidden />
                          <span className={styles.linkText}>{item.title}</span>
                        </a>
                      ) : (
                        <span className={styles.linkText}>
                          {item.title} · link inválido
                        </span>
                      )}
                      {renderRemoveAction(item.id, item.title)}
                    </li>
                  );
                })}
              </ul>
            )}

            <form className={styles.form} onSubmit={(event) => void handleAddComfort(event)}>
              <label className={styles.label} htmlFor="care-comfort-title">
                Nome do link
              </label>
              <input
                id="care-comfort-title"
                className={styles.input}
                value={titleDraft}
                maxLength={120}
                onChange={(event) => setTitleDraft(event.target.value)}
                placeholder="Playlist calma"
                autoComplete="off"
              />
              <label className={styles.label} htmlFor="care-comfort-url">
                Endereço
              </label>
              <input
                id="care-comfort-url"
                className={styles.input}
                value={bodyDraft}
                maxLength={2048}
                onChange={(event) => setBodyDraft(event.target.value)}
                placeholder="https://…"
                inputMode="url"
                autoComplete="off"
                spellCheck={false}
              />
              <button
                type="submit"
                className={styles.primaryButton}
                disabled={pendingKey === "comfort-create"}
              >
                <Plus size={18} aria-hidden /> Adicionar link
              </button>
            </form>
          </>
        )}

        {activeKind === "phrase" && (
          <>
            {phrases.length === 0 ? (
              <div className={styles.empty}>
                <MessageCircle size={24} aria-hidden className={styles.emptyIcon} />
                <p className={styles.emptyTitle}>{KIND_EMPTY.phrase.title}</p>
                <p className={styles.emptyText}>{KIND_EMPTY.phrase.description}</p>
              </div>
            ) : (
              <ul className={styles.phraseList}>
                {phrases.map((item) => (
                  <li key={item.id} className={styles.phraseRow}>
                    <button
                      type="button"
                      className={styles.phraseTile}
                      onClick={() => setOpenPhrase(item.title)}
                    >
                      {item.title}
                    </button>
                    {renderRemoveAction(item.id, item.title)}
                  </li>
                ))}
              </ul>
            )}

            <form className={styles.form} onSubmit={(event) => void handleAddPhrase(event)}>
              <label className={styles.label} htmlFor="care-phrase-title">
                Nova frase
              </label>
              <input
                id="care-phrase-title"
                className={styles.input}
                value={titleDraft}
                maxLength={160}
                onChange={(event) => setTitleDraft(event.target.value)}
                placeholder="Estou aqui. Sem pressa."
                autoComplete="off"
              />
              <button
                type="submit"
                className={styles.primaryButton}
                disabled={pendingKey === "phrase-create"}
              >
                <Plus size={18} aria-hidden /> Adicionar frase
              </button>
            </form>
          </>
        )}

        {activeKind === "orientation" && (
          <div className={styles.form}>
            <label className={styles.label} htmlFor="care-orientation">
              Orientação de agora
            </label>
            <p className={styles.hint}>
              Um lembrete curto sobre quem está na frente e o que ajuda neste momento.
            </p>
            <textarea
              id="care-orientation"
              className={styles.textarea}
              value={orientationValue}
              maxLength={600}
              onChange={(event) => setOrientationDraft(event.target.value)}
              placeholder="Ex.: Agora é a Ana. Podem falar devagar."
            />
            <button
              type="button"
              className={styles.primaryButton}
              onClick={() => void handleSaveSetting("orientation")}
              disabled={pendingKey === "setting-orientation"}
            >
              Salvar orientação
            </button>
          </div>
        )}

        {activeKind === "sensory" && (
          <div className={styles.form}>
            <p className={styles.label}>O que ajuda agora</p>
            <p className={styles.hint}>Toque para marcar. Vale como lembrete, não como regra.</p>
            <div className={styles.tags}>
              {tagOptions.map((tag) => {
                const selected = selectedTags.includes(tag);
                return (
                  <button
                    key={tag}
                    type="button"
                    className={selected ? `${styles.tag} ${styles.tagSelected}` : styles.tag}
                    aria-pressed={selected}
                    onClick={() => setTagsDraft(toggleTag(selectedTags, tag))}
                  >
                    {selected && <Check size={15} aria-hidden />}
                    {tag}
                  </button>
                );
              })}
            </div>
            <label className={styles.label} htmlFor="care-sensory-note">
              Observação sensorial (opcional)
            </label>
            <textarea
              id="care-sensory-note"
              className={styles.textarea}
              value={sensoryValue}
              maxLength={600}
              onChange={(event) => setSensoryDraft(event.target.value)}
              placeholder="Ex.: luz indireta, sem música alta."
            />
            <button
              type="button"
              className={styles.primaryButton}
              onClick={() => void handleSaveSetting("sensory")}
              disabled={pendingKey === "setting-sensory"}
            >
              <Sparkles size={18} aria-hidden /> Salvar sensorial
            </button>
          </div>
        )}

        {activeKind !== "comfort" && activeKind !== "phrase" && (
          <p className={styles.hint}>Visível apenas para o seu sistema.</p>
        )}
      </div>

      <p className={styles.footer}>
        Links só abrem quando você toca. Frases ficam em tela cheia até você fechar.
      </p>

      {openPhrase !== null && (
        <div
          className={styles.phraseOverlay}
          role="dialog"
          aria-modal="true"
          aria-label="Frase em tela cheia"
        >
          <button
            ref={closePhraseRef}
            type="button"
            className={styles.overlayClose}
            onClick={() => setOpenPhrase(null)}
            aria-label="Fechar frase"
          >
            <X size={22} aria-hidden />
          </button>
          <p className={styles.overlayText}>{openPhrase}</p>
          <p className={styles.overlayHint}>Toque em fechar quando terminar</p>
        </div>
      )}
    </section>
  );
}
