"use client";

import { useLanguage } from "@/components/providers/LanguageProvider";
import { todayCopy, displayTitle } from "./today-i18n";

import { PenLine, Plus } from "lucide-react";
import { useEffect, useId, useState, type FormEvent } from "react";

import styles from "./Today.module.css";
import type { PanelProps } from "./types";
import {
  ENERGY_OPTIONS,
  MOOD_OPTIONS,
  buildTimeline,
  effectiveDayKey,
  formatLocalDayKey,
  formatLongDate,
  formatShortDate,
  joinNames,
  memberNames,
  messageFromError,
  moodLabel,
  parseCheckin,
  parsePreferences,
  sortedByRecency,
  type Energy,
} from "./TodayLogic";

export default function Today({ items, members, frontIds, create, update }: PanelProps) {
  const { language } = useLanguage();
  const c = todayCopy[language];
  const ids = useId();
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const refresh = () => setNow(new Date());
    const timer = window.setInterval(refresh, 60000);
    window.addEventListener("focus", refresh);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", refresh);
    };
  }, []);
  const todayKey = formatLocalDayKey(now);

  const preferences = parsePreferences(items);
  const activeNames = memberNames(frontIds, members, language);

  const handoffs = sortedByRecency(items.filter((item) => item.kind === "handoff")).slice(0, 3);
  const journals = sortedByRecency(
    items.filter(
      (item) =>
        ["uncertain", "aware", "diary"].includes(item.kind) && effectiveDayKey(item) === todayKey,
    ),
  ).slice(0, 3);

  // The current front, recent handoffs and journal entries already have their own places.
  const shown = new Set([...handoffs, ...journals].map((item) => item.id));
  const timeline = buildTimeline(
    items.filter((item) => !shown.has(item.id)),
    [],
    members,
    now,
    language,
  );

  const todayCheckinItem =
    sortedByRecency(
      items.filter(
        (item) =>
          item.kind === "checkin" && effectiveDayKey(item) === todayKey && parseCheckin(item) !== null,
      ),
    )[0] ?? null;
  const checkin = parseCheckin(todayCheckinItem);

  const [busy, setBusy] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<{
    target: string;
    tone: "ok" | "error";
    text: string;
  } | null>(null);

  // Handoff form
  const [handoffOpen, setHandoffOpen] = useState(false);
  const [handoffTitle, setHandoffTitle] = useState("");
  const [handoffBody, setHandoffBody] = useState("");
  const [handoffMember, setHandoffMember] = useState("");

  // Check-in form
  const [checkinOpen, setCheckinOpen] = useState(false);
  const [energy, setEnergy] = useState<Energy | null>(null);
  const [mood, setMood] = useState("");
  const [needs, setNeeds] = useState("");
  const currentNeeds = todayCheckinItem?.extra.needs;
  const conditional = items.filter(
    (item) => item.kind === "conditional" && item.memberId && frontIds.includes(item.memberId),
  );

  // Journal form
  const [journalOpen, setJournalOpen] = useState(false);
  const [journalBody, setJournalBody] = useState("");
  const [journalUncertain, setJournalUncertain] = useState(false);
  const [journalCoAware, setJournalCoAware] = useState(false);

  // Day capture form
  const [dayOpen, setDayOpen] = useState(false);
  const [dayKind, setDayKind] = useState<"context" | "task" | "event">("context");
  const [dayTitle, setDayTitle] = useState("");

  const showCheckinForm = !checkin || checkinOpen;

  async function run(key: string, task: () => Promise<void>, okMessage?: string) {
    if (busy) return;
    setBusy(key);
    setFeedback(null);
    try {
      await task();
      if (okMessage) setFeedback({ target: key.split("-")[0], tone: "ok", text: okMessage });
    } catch (error) {
      setFeedback({ target: key.split("-")[0], tone: "error", text: messageFromError(error, language) });
    } finally {
      setBusy(null);
    }
  }

  function statusFor(target: string) {
    if (feedback?.target !== target) return null;
    return (
      <p
        className={
          styles.feedback + " " + (feedback.tone === "ok" ? styles.feedbackOk : styles.feedbackError)
        }
        role={feedback.tone === "error" ? "alert" : "status"}
      >
        {feedback.text}
      </p>
    );
  }

  function handleHandoffSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const body = handoffBody.trim();
    if (!body) return;
    void run(
      "handoff",
      async () => {
        await create({
          kind: "handoff",
          title: handoffTitle.trim() || c.handoff,
          body,
          memberId: handoffMember || null,
          date: todayKey,
          extra: handoffTitle.trim() ? {} : { generatedTitle: "handoff" },
        });
        setHandoffTitle("");
        setHandoffBody("");
        setHandoffMember("");
        setHandoffOpen(false);
      },
      c.handoffSaved,
    );
  }

  function handleCheckinSave() {
    if (!energy) return;
    const cleanMood = mood.trim() || null;
    const extra = {
      ...(todayCheckinItem?.extra ?? {}),
      energy,
      mood: cleanMood,
      needs: needs.trim(),
    };
    void run(
      "checkin",
      async () => {
        if (todayCheckinItem) {
          await update(todayCheckinItem.id, {
            title: todayCheckinItem.title || c.checkin,
            date: todayCheckinItem.date ?? todayKey,
            extra,
          });
        } else {
          await create({
            kind: "checkin",
            title: c.checkin,
            date: todayKey,
            extra: { ...extra, generatedTitle: "checkin" },
          });
        }
        setCheckinOpen(false);
      },
      c.checkinSaved,
    );
  }

  function handleJournalSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const body = journalBody.trim();
    if (!body) return;
    const title = journalUncertain ? c.uncertain : journalCoAware ? c.aware : c.diary;
    void run(
      "journal",
      async () => {
        await create({
          kind: journalUncertain ? "uncertain" : journalCoAware ? "aware" : "diary",
          title,
          body,
          date: todayKey,
          extra: {
            generatedTitle: journalUncertain ? "uncertain" : journalCoAware ? "aware" : "diary",
            independent: true,
            uncertain: journalUncertain,
            coAware: journalCoAware,
          },
        });
        setJournalBody("");
        setJournalUncertain(false);
        setJournalCoAware(false);
        setJournalOpen(false);
      },
      c.journalSaved,
    );
  }

  function handleDaySubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const title = dayTitle.trim();
    if (!title) return;
    void run(
      "day",
      async () => {
        await create({
          kind: dayKind,
          title,
          body: "",
          date: todayKey,
          extra: {},
        });
        setDayTitle("");
        setDayOpen(false);
      },
      c.added,
    );
  }

  function handleTogglePreference(key: "lowStim" | "noPressure") {
    const nextLowStim = key === "lowStim" ? !preferences.lowStim : preferences.lowStim;
    const nextNoPressure = key === "noPressure" ? !preferences.noPressure : preferences.noPressure;
    const extra: Record<string, unknown> = {
      ...(preferences.item?.extra ?? {}),
      lowStim: nextLowStim,
      noPressure: nextNoPressure,
    };
    void run(
      `prefs-${key}`,
      async () => {
        if (preferences.item) {
          await update(preferences.item.id, { extra });
        } else {
          await create({
            kind: "preferences",
            title: c.preferences,
            date: todayKey,
            extra: { ...extra, generatedTitle: "preferences" },
          });
        }
      },
      c.preferencesSaved,
    );
  }

  function count(value: number) {
    return !preferences.noPressure && value > 1 ? <small>{value}</small> : null;
  }

  return (
    <div
      className={styles.root}
      data-low-stim={preferences.lowStim}
      data-no-pressure={preferences.noPressure}
    >
      <header className={styles.date}>
        <div>
          <time dateTime={todayKey}>{formatLongDate(now, language)}</time>
          <p>
            {activeNames.length ? (
              <>
                {c.currentFront} <strong>{joinNames(activeNames, language)}</strong>
              </>
            ) : (
              c.noFront
            )}
          </p>
        </div>
        {!preferences.lowStim && (
          <svg className={styles.horizon} viewBox="0 0 108 62" fill="none" aria-hidden="true">
            <path d="M25 40a28 28 0 0 1 56 0" fill="var(--ios-orange)" opacity=".65" />
            <g stroke="currentColor" strokeWidth="1.8" strokeLinecap="round">
              <path d="M5 40h100M19 47h43m9 0h20M39 54h31" />
              <path d="M11 33c7 0 8-4 15-4s11 6 22 6m17-14c6 0 10-6 16-6s10 5 16 5" />
            </g>
          </svg>
        )}
      </header>

      <div className={styles.columns}>
        <div>
          <section aria-labelledby={ids + "-handoff"}>
            <h2 id={ids + "-handoff"}>
              {c.leftOff} {count(handoffs.length)}
            </h2>
            {handoffs.length === 0 && <p className={styles.hint}>{c.handoffEmpty}</p>}
            {handoffs.map((item) => {
              const recipient = members.find((person) => person.id === item.memberId);
              return (
                <article key={item.id}>
                  <h3>{displayTitle(item, language) || c.handoff}</h3>
                  <p>{item.body}</p>
                  <footer>
                    {recipient && (
                      <span>
                        {c.toMember} {recipient.name}
                      </span>
                    )}
                    <time dateTime={item.createdAt}>{formatShortDate(item, language)}</time>
                  </footer>
                </article>
              );
            })}
            <button
              className={styles.primary}
              type="button"
              aria-expanded={handoffOpen}
              onClick={() => setHandoffOpen((open) => !open)}
            >
              <PenLine size={17} aria-hidden="true" />
              {handoffOpen ? c.closeNote : c.writeNote}
            </button>
            {handoffOpen && (
              <form className={styles.form} onSubmit={handleHandoffSubmit}>
                <label className={styles.label}>
                  {c.optionalTitle}
                  <input
                    className={styles.input}
                    value={handoffTitle}
                    onChange={(event) => setHandoffTitle(event.target.value)}
                    placeholder={c.exampleTitle}
                    maxLength={120}
                  />
                </label>
                <label className={styles.label}>
                  {c.next}
                  <textarea
                    className={styles.textarea}
                    value={handoffBody}
                    onChange={(event) => setHandoffBody(event.target.value)}
                    placeholder={c.nextHint}
                    required
                    maxLength={4000}
                  />
                </label>
                {members.length > 0 ? (
                  <label className={styles.label}>
                    {c.forWho}
                    <select
                      className={styles.select}
                      value={handoffMember}
                      onChange={(event) => setHandoffMember(event.target.value)}
                    >
                      <option value="">{c.anyone}</option>
                      {members.map((member) => (
                        <option key={member.id} value={member.id}>
                          {member.name}
                        </option>
                      ))}
                    </select>
                  </label>
                ) : null}
                <div className={styles.actions}>
                  <button
                    type="submit"
                    className={styles.button}
                    disabled={!handoffBody.trim() || busy === "handoff"}
                  >
                    {busy === "handoff" ? c.saving : c.saveHandoff}
                  </button>
                </div>
              </form>
            )}
            {statusFor("handoff")}
          </section>

          {conditional.length > 0 && (
            <section aria-labelledby={ids + "-conditional"}>
              <h2 id={ids + "-conditional"}>{c.forFront}</h2>
              {conditional.map((item) => (
                <article key={item.id}>
                  <h3>{item.title}</h3>
                  <p>{item.body}</p>
                </article>
              ))}
            </section>
          )}

          <section aria-labelledby={ids + "-timeline"}>
            <h2 id={ids + "-timeline"}>
              {c.timeline} {count(timeline.length)}
            </h2>
            {timeline.length === 0 ? (
              <p className={styles.hint}>{c.nothing}</p>
            ) : (
              <ol className={styles.timeline}>
                {timeline.map((entry) => (
                  <li key={entry.id}>
                    <span>{entry.time || c.now}</span>
                    <div>
                      <strong>
                        {entry.label}
                        {entry.done && " " + c.done}
                      </strong>
                      {entry.detail && <p>{entry.detail}</p>}
                      {entry.kind !== "front" && <small>{entry.kindLabel}</small>}
                    </div>
                  </li>
                ))}
              </ol>
            )}
            <button
              className={styles.link}
              type="button"
              aria-expanded={dayOpen}
              onClick={() => setDayOpen((open) => !open)}
            >
              <Plus size={17} aria-hidden="true" />
              {dayOpen ? c.close : c.addToday}
            </button>
            {dayOpen && (
              <form className={styles.form} onSubmit={handleDaySubmit}>
                <div className={styles.form}>
                  <label className={styles.label}>
                    {c.type}
                    <select
                      className={styles.select}
                      value={dayKind}
                      onChange={(event) =>
                        setDayKind(event.target.value as "context" | "task" | "event")
                      }
                    >
                      <option value="context">{c.context}</option>
                      <option value="task">{c.task}</option>
                      <option value="event">{c.event}</option>
                    </select>
                  </label>
                  <label className={styles.label}>
                    {c.title}
                    <input
                      className={styles.input}
                      value={dayTitle}
                      onChange={(event) => setDayTitle(event.target.value)}
                      placeholder={c.exampleTask}
                      required
                      maxLength={160}
                    />
                  </label>
                </div>
                <div className={styles.actions}>
                  <button
                    type="submit"
                    className={styles.button}
                    disabled={!dayTitle.trim() || busy === "day"}
                  >
                    {busy === "day" ? c.adding : c.addToday}
                  </button>
                </div>
              </form>
            )}
            {statusFor("day")}
          </section>
        </div>

        <div>
          <section aria-labelledby={ids + "-checkin"}>
            <h2 id={ids + "-checkin"}>{showCheckinForm ? c.prompt : c.summary}</h2>
            {showCheckinForm ? (
              <form
                className={styles.form}
                onSubmit={(event) => {
                  event.preventDefault();
                  handleCheckinSave();
                }}
              >
                <fieldset>
                  <legend>{c.energy}</legend>
                  <div className={styles.energy}>
                    {ENERGY_OPTIONS.map((option) => (
                      <label key={option} title={c[`${option}Hint`]}>
                        <input
                          type="radio"
                          name={ids + "-energy"}
                          value={option}
                          checked={energy === option}
                          onChange={() => setEnergy(option)}
                        />
                        {c[option]}
                      </label>
                    ))}
                  </div>
                </fieldset>
                <label className={styles.label}>
                  {c.mood}
                  <select
                    className={styles.select}
                    value={mood}
                    onChange={(event) => setMood(event.target.value)}
                  >
                    <option value="">—</option>
                    {MOOD_OPTIONS.map((option) => (
                      <option key={option} value={option}>
                        {c[option]}
                      </option>
                    ))}
                  </select>
                </label>
                <label className={styles.label}>
                  {c.needs}
                  <input
                    className={styles.input}
                    maxLength={200}
                    value={needs}
                    onChange={(event) => setNeeds(event.target.value)}
                    placeholder={c.needsExample}
                  />
                </label>
                <div className={styles.actions}>
                  <button type="submit" className={styles.button} disabled={!energy || busy !== null}>
                    {busy === "checkin" ? c.saving : c.saveCheckin}
                  </button>
                  {checkin && (
                    <button type="button" className={styles.link} onClick={() => setCheckinOpen(false)}>
                      {c.cancel}
                    </button>
                  )}
                </div>
              </form>
            ) : (
              <>
                <p>
                  {language === "en"
                    ? c[checkin.energy] + " " + c.energy.toLowerCase()
                    : c.energy + " " + c[checkin.energy].toLocaleLowerCase(language)}
                  {checkin.mood && " · " + moodLabel(checkin.mood, language)}
                </p>
                {typeof currentNeeds === "string" && currentNeeds && <p>{currentNeeds}</p>}
                <button
                  className={styles.link}
                  type="button"
                  onClick={() => {
                    setEnergy(checkin.energy);
                    setMood(checkin.mood ?? "");
                    setNeeds(typeof currentNeeds === "string" ? currentNeeds : "");
                    setCheckinOpen(true);
                  }}
                >
                  {c.editCheckin}
                </button>
              </>
            )}
            {statusFor("checkin")}
          </section>

          <section aria-labelledby={ids + "-journal"}>
            <h2 id={ids + "-journal"}>
              {c.diary} {count(journals.length)}
            </h2>
            {journals.length === 0 && <p className={styles.hint}>{c.journalEmpty}</p>}
            {journals.map((item) => (
              <article key={item.id}>
                <h3>{displayTitle(item, language) || c.diary}</h3>
                <p>{item.body}</p>
                <footer>
                  {item.extra.uncertain === true && item.kind !== "uncertain" && (
                    <span>{c.uncertain}</span>
                  )}
                  {item.extra.coAware === true && item.kind !== "aware" && <span>{c.aware}</span>}
                  <time dateTime={item.createdAt}>{formatShortDate(item, language)}</time>
                </footer>
              </article>
            ))}
            <p className={styles.hint}>{c.independent}</p>
            <button
              type="button"
              className={styles.link}
              aria-expanded={journalOpen}
              onClick={() => setJournalOpen((open) => !open)}
            >
              <PenLine size={17} aria-hidden="true" />
              {journalOpen ? c.closeJournal : c.writeJournal}
            </button>
            {journalOpen && (
              <form className={styles.form} onSubmit={handleJournalSubmit}>
                <label className={styles.label}>
                  {c.notice}
                  <textarea
                    className={styles.textarea}
                    value={journalBody}
                    onChange={(event) => setJournalBody(event.target.value)}
                    placeholder={c.noticeHint}
                    required
                    maxLength={4000}
                  />
                </label>
                <label className={styles.checkRow}>
                  <input
                    type="checkbox"
                    checked={journalUncertain}
                    onChange={(event) => setJournalUncertain(event.target.checked)}
                  />
                  <span>{c.uncertainDetail}</span>
                </label>
                <label className={styles.checkRow}>
                  <input
                    type="checkbox"
                    checked={journalCoAware}
                    onChange={(event) => setJournalCoAware(event.target.checked)}
                  />
                  <span>{c.awareDetail}</span>
                </label>
                <div className={styles.actions}>
                  <button
                    type="submit"
                    className={styles.button}
                    disabled={!journalBody.trim() || busy === "journal"}
                  >
                    {busy === "journal" ? c.saving : c.log}
                  </button>
                </div>
              </form>
            )}
            {statusFor("journal")}
          </section>

          <details className={styles.prefs}>
            <summary>{c.preferences}</summary>
            <p className={styles.hint}>{c.prefsHint}</p>
            <div className={styles.prefsList}>
              <label className={styles.switchRow}>
                <span className={styles.switchText}>
                  <span className={styles.switchTitle}>{c.lowStim}</span>
                  <span className={styles.switchHint}>{c.lowStimHint}</span>
                </span>
                <input
                  type="checkbox"
                  role="switch"
                  className={styles.switchInput}
                  checked={preferences.lowStim}
                  disabled={busy === "prefs-lowStim"}
                  onChange={() => handleTogglePreference("lowStim")}
                />
              </label>
              <label className={styles.switchRow}>
                <span className={styles.switchText}>
                  <span className={styles.switchTitle}>{c.noPressure}</span>
                  <span className={styles.switchHint}>{c.noCounts}</span>
                </span>
                <input
                  type="checkbox"
                  role="switch"
                  className={styles.switchInput}
                  checked={preferences.noPressure}
                  disabled={busy === "prefs-noPressure"}
                  onChange={() => handleTogglePreference("noPressure")}
                />
              </label>
            </div>

            {statusFor("prefs")}
          </details>
        </div>
      </div>
      <p className="sr-only" aria-live="polite">
        {preferences.lowStim && c.lowActive}
        {preferences.noPressure && " " + c.noPressureActive}
      </p>
    </div>
  );
}
