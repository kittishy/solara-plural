"use client";

import * as React from "react";
import { Check, ArrowUpRight, Plus, Trash2, X } from "lucide-react";
import type { ItemInput, PanelProps } from "./types";
import {
  CARE_KINDS,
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

import { useLanguage } from "@/components/providers/LanguageProvider";
import { useBackHandler } from "@/components/navigation/useBackHandler";
import { careMessages, sensoryLabel, type CareMessage } from "./CareCopy";

export default function Care({ items, create, update, remove }: PanelProps) {
  const { language } = useLanguage();
  const text = (key: CareMessage) => careMessages[key][language];
  const [activeKind, setActiveKind] = React.useState<CareKind>("comfort");
  const [titleDraft, setTitleDraft] = React.useState("");
  const [phraseDraft, setPhraseDraft] = React.useState("");
  const [bodyDraft, setBodyDraft] = React.useState("");
  const [orientationDraft, setOrientationDraft] = React.useState<string | null>(
    null,
  );
  const [sensoryDraft, setSensoryDraft] = React.useState<string | null>(null);
  const [tagsDraft, setTagsDraft] = React.useState<string[] | null>(null);
  const [pendingKey, setPendingKey] = React.useState<string | null>(null);
  const [error, setError] = React.useState<CareMessage | null>(null);
  const [savedKind, setSavedKind] = React.useState<CareKind | null>(null);
  const [confirmId, setConfirmId] = React.useState<string | null>(null);
  const [openPhrase, setOpenPhrase] = React.useState<string | null>(null);
  useBackHandler(openPhrase !== null, () => setOpenPhrase(null));
  const phraseDialog = React.useRef<HTMLDialogElement>(null);

  const grouped = groupByCareKind(items);
  const phrases = phraseItems(items);
  const orientationRecord = items.find((item) => item.kind === "orientation");
  const sensoryRecord = items.find((item) => item.kind === "sensory");
  const orientationValue =
    orientationDraft ?? settingValue(items, "orientation");
  const sensoryValue = sensoryDraft ?? settingValue(items, "sensory");
  const persistedTags = sensoryTagsFromExtra(sensoryRecord?.extra ?? {});
  const selectedTags = tagsDraft ?? persistedTags;
  const tagOptions = Array.from(
    new Set<string>([...SENSORY_TAGS, ...persistedTags]),
  );

  React.useEffect(() => {
    if (openPhrase === null) return;
    const dialog = phraseDialog.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, [openPhrase]);

  const run = async (
    key: string,
    action: () => Promise<void>,
  ): Promise<boolean> => {
    setPendingKey(key);
    setError(null);
    setSavedKind(null);
    try {
      await action();
      return true;
    } catch {
      setError("saveError");
      return false;
    } finally {
      setPendingKey(null);
    }
  };

  const switchKind = (kind: CareKind) => {
    if (activeKind === kind) return;
    setActiveKind(kind);
    setError(null);
    setSavedKind(null);
    setConfirmId(null);
  };

  const handleAddComfort = async (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const title = titleDraft.trim();
    if (!title) {
      setError("linkNameError");
      return;
    }
    const link = normalizeComfortUrl(bodyDraft);
    if (!link.ok) {
      setError(link.reason === "empty" ? "linkMissing" : "linkProtocol");
      return;
    }
    const ok = await run("comfort-create", () =>
      create({ kind: "comfort", title, body: link.url }),
    );
    if (ok) {
      setTitleDraft("");
      setBodyDraft("");
      setSavedKind("comfort");
    }
  };

  const handleAddPhrase = async (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const title = phraseDraft.trim();
    if (!title) {
      setError("phraseMissing");
      return;
    }
    const ok = await run("phrase-create", () =>
      create({ kind: "phrase", title }),
    );
    if (ok) {
      setPhraseDraft("");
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
    if (existing) input.title = existing.title;
    input.extra = {
      ...existing?.extra,
      ...(!existing ? { generatedTitle: kind } : {}),
      ...(kind === "sensory" ? { tags: selectedTags } : {}),
    };
    const ok = await run(`setting-${kind}`, () =>
      existing ? update(existing.id, input) : create(input),
    );
    if (ok) {
      if (kind === "orientation") setOrientationDraft(null);
      else {
        setSensoryDraft(null);
        setTagsDraft(null);
      }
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
          {text("remove")}
        </button>
        <button
          type="button"
          className={styles.quietButton}
          onClick={() => setConfirmId(null)}
        >
          {text("cancel")}
        </button>
      </span>
    ) : (
      <button
        type="button"
        className={styles.iconButton}
        aria-label={`${text("remove")} ${label}`}
        onClick={() => setConfirmId(id)}
      >
        <Trash2 size={18} aria-hidden />
      </button>
    );

  return (
    <section className={styles.root} aria-label={text("title")}>
      <div
        className={styles.tabs}
        role="tablist"
        aria-label={text("categories")}
      >
        {CARE_KINDS.map((kind, index) => (
          <button
            key={kind}
            type="button"
            role="tab"
            id={`care-tab-${kind}`}
            aria-selected={activeKind === kind}
            aria-controls={
              activeKind === kind ? `care-panel-${kind}` : undefined
            }
            tabIndex={activeKind === kind ? 0 : -1}
            onKeyDown={(event) => {
              const count = CARE_KINDS.length;
              const target = (
                {
                  ArrowRight: (index + 1) % count,
                  ArrowLeft: (index + count - 1) % count,
                  Home: 0,
                  End: count - 1,
                } as Record<string, number>
              )[event.key];
              if (typeof target !== "number") return;
              event.preventDefault();
              switchKind(CARE_KINDS[target]);
              document
                .getElementById("care-tab-" + CARE_KINDS[target])
                ?.focus();
            }}
            className={styles.tab}
            onClick={() => switchKind(kind)}
          >
            {text(kind)}
          </button>
        ))}
      </div>

      {error && (
        <p className={styles.error} role="alert">
          {text(error)}
        </p>
      )}
      {savedKind && !error && (
        <p className={styles.status} role="status">
          <Check size={15} aria-hidden /> {text("saved")}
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
              <p className={styles.emptyText}>{text("emptyComfortHint")}</p>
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
                          <ArrowUpRight size={18} aria-hidden />
                          <span className={styles.linkText}>{item.title}</span>
                        </a>
                      ) : (
                        <span className={styles.linkText}>
                          {item.title} · {text("invalidLink")}
                        </span>
                      )}
                      {renderRemoveAction(item.id, item.title)}
                    </li>
                  );
                })}
              </ul>
            )}

            <form
              className={styles.form}
              onSubmit={(event) => void handleAddComfort(event)}
            >
              <label className={styles.label} htmlFor="care-comfort-title">
                {text("linkName")}
              </label>
              <input
                id="care-comfort-title"
                className={styles.input}
                value={titleDraft}
                maxLength={120}
                onChange={(event) => setTitleDraft(event.target.value)}
                placeholder={text("linkExample")}
                autoComplete="off"
              />
              <label className={styles.label} htmlFor="care-comfort-url">
                {text("linkUrl")}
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
                <Plus size={18} aria-hidden /> {text("addLink")}
              </button>
            </form>
          </>
        )}

        {activeKind === "phrase" && (
          <>
            {phrases.length === 0 ? (
              <p className={styles.emptyText}>{text("emptyPhraseHint")}</p>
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

            <form
              className={styles.form}
              onSubmit={(event) => void handleAddPhrase(event)}
            >
              <label className={styles.label} htmlFor="care-phrase-title">
                {text("newPhrase")}
              </label>
              <input
                id="care-phrase-title"
                className={styles.input}
                value={phraseDraft}
                maxLength={160}
                onChange={(event) => setPhraseDraft(event.target.value)}
                placeholder={text("phraseExample")}
                autoComplete="off"
              />
              <button
                type="submit"
                className={styles.primaryButton}
                disabled={pendingKey === "phrase-create"}
              >
                <Plus size={18} aria-hidden /> {text("addPhrase")}
              </button>
            </form>
          </>
        )}

        {activeKind === "orientation" && (
          <div className={styles.form}>
            <label className={styles.label} htmlFor="care-orientation">
              {text("orientationLabel")}
            </label>
            <p className={styles.hint}>{text("orientationHint")}</p>
            <textarea
              id="care-orientation"
              className={styles.textarea}
              value={orientationValue}
              maxLength={600}
              onChange={(event) => setOrientationDraft(event.target.value)}
              placeholder={text("orientationExample")}
            />
            <button
              type="button"
              className={styles.primaryButton}
              onClick={() => void handleSaveSetting("orientation")}
              disabled={pendingKey === "setting-orientation"}
            >
              {text("saveOrientation")}
            </button>
          </div>
        )}

        {activeKind === "sensory" && (
          <div className={styles.form}>
            <p className={styles.label}>{text("sensoryLabel")}</p>
            <p className={styles.hint}>{text("sensoryHint")}</p>
            <div className={styles.tags}>
              {tagOptions.map((tag) => {
                const selected = selectedTags.includes(tag);
                return (
                  <button
                    key={tag}
                    type="button"
                    className={
                      selected
                        ? `${styles.tag} ${styles.tagSelected}`
                        : styles.tag
                    }
                    aria-pressed={selected}
                    onClick={() => setTagsDraft(toggleTag(selectedTags, tag))}
                  >
                    <span className={styles.mark} aria-hidden>
                      {selected && <Check size={15} />}
                    </span>
                    {sensoryLabel(tag, language)}
                  </button>
                );
              })}
            </div>
            <label className={styles.label} htmlFor="care-sensory-note">
              {text("sensoryNote")}
            </label>
            <textarea
              id="care-sensory-note"
              className={styles.textarea}
              value={sensoryValue}
              maxLength={600}
              onChange={(event) => setSensoryDraft(event.target.value)}
              placeholder={text("sensoryExample")}
            />
            <button
              type="button"
              className={styles.primaryButton}
              onClick={() => void handleSaveSetting("sensory")}
              disabled={pendingKey === "setting-sensory"}
            >
              {text("saveSensory")}
            </button>
          </div>
        )}

        {activeKind !== "comfort" && activeKind !== "phrase" && (
          <p className={styles.hint}>{text("private")}</p>
        )}
      </div>

      {openPhrase !== null && (
        <dialog
          ref={phraseDialog}
          onCancel={() => setOpenPhrase(null)}
          className={styles.phraseOverlay}
          aria-modal="true"
          aria-label={text("fullScreen")}
        >
          <button
            type="button"
            className={styles.overlayClose}
            onClick={() => setOpenPhrase(null)}
            aria-label={text("closePhrase")}
          >
            <X size={22} aria-hidden />
          </button>
          <p className={styles.overlayText}>{openPhrase}</p>
          <p className={styles.overlayHint}>{text("closeHint")}</p>
        </dialog>
      )}
    </section>
  );
}
