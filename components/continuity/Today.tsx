"use client";

import { useLanguage } from "@/components/providers/LanguageProvider";
import { todayCopy, displayTitle } from "./today-i18n";

import {
  BatteryMedium,
  CalendarDays,
  CloudSun,
  MessageCircle,
  NotebookPen,
  PenLine,
  SlidersHorizontal,
  Sun,
} from "lucide-react";
import { useEffect, useId, useState, type CSSProperties, type FormEvent } from "react";

import styles from "./Today.module.css";
import type { PanelProps } from "./types";
import {
  ENERGY_OPTIONS, MOOD_OPTIONS, buildTimeline, effectiveDayKey,
  formatLocalDayKey, formatLongDate, formatShortDate, frontMessage, joinNames,
  memberNames, messageFromError, moodLabel, parseCheckin, parsePreferences,
  sortedByRecency, type Energy,
} from "./TodayLogic";

export default function Today({
  items,
  members,
  frontIds,
  create,
  update,
}: PanelProps) {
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
  const timeline = buildTimeline(items, frontIds, members, now, language);

  const handoffs = sortedByRecency(
    items.filter((item) => item.kind === "handoff"),
  ).slice(0, 3);
  const journals = sortedByRecency(
    items.filter((item) => ["uncertain", "aware", "diary"].includes(item.kind) && effectiveDayKey(item) === todayKey),
  ).slice(0, 3);

  const todayCheckinItem =
    sortedByRecency(
      items.filter(
        (item) =>
          item.kind === "checkin" &&
          effectiveDayKey(item) === todayKey &&
          parseCheckin(item) !== null,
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
  const conditional = items.filter(item => item.kind === "conditional" && item.memberId && frontIds.includes(item.memberId));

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

  async function run(
    key: string,
    task: () => Promise<void>,
    okMessage?: string,
  ) {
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
      <p className={styles.feedback + " " + (feedback.tone === "ok" ? styles.feedbackOk : styles.feedbackError)}
         role={feedback.tone === "error" ? "alert" : "status"}>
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
    const title = journalUncertain
      ? c.uncertain
      : journalCoAware
        ? c.aware
        : c.diary;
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
    const nextLowStim =
      key === "lowStim" ? !preferences.lowStim : preferences.lowStim;
    const nextNoPressure =
      key === "noPressure" ? !preferences.noPressure : preferences.noPressure;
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

  const handoffLabelId = `${ids}-handoff`;
  const checkinLegendId = `${ids}-energy`;
  const moodLegendId = `${ids}-mood`;
  const journalLabelId = `${ids}-journal`;
  const dayLabelId = `${ids}-day`;

  return (
    <div
      className={styles.root}
      data-low-stim={preferences.lowStim ? "true" : "false"}
      data-no-pressure={preferences.noPressure ? "true" : "false"}
    >
      <section className={styles.hero} aria-labelledby={`${ids}-hero-title`}>

        <p className={styles.dateLine}>{formatLongDate(now, language)}</p>
        <h2 id={`${ids}-hero-title`} className={styles.greeting}>
          {activeNames.length > 0
            ? `${c.greeting} ${joinNames(activeNames, language)}.`
            : c.oneDay}
        </h2>
        <p className={styles.message}>
          {frontMessage(activeNames, checkin, preferences, language)}
        </p>
        <div className={styles.frontRow}>
          {frontIds.length > 0 ? (
            frontIds.map((id, index) => {
              const member = members.find((entry) => entry.id === id);
              const color = member?.color ?? undefined;
              return (
                <span
                  key={id}
                  className={styles.frontChip}
                  style={
                    color
                      ? ({ "--chip-color": color } as CSSProperties)
                      : undefined
                  }
                >
                  <span className={styles.dot} aria-hidden="true" />
                  {activeNames[index]}
                </span>
              );
            })
          ) : (
            <p className={styles.frontQuiet}>
              <Sun size={15} aria-hidden="true" />
              {c.noFront}
            </p>
          )}
        </div>
      </section>

      {conditional.length > 0 && (
        <section className={styles.card}>
          <h2 className={styles.sectionTitle}>{c.forFront}</h2>
          <ul className={styles.entryList}>
            {conditional.map(item => (
              <li key={item.id} className={styles.entry}>
                <p className={styles.entryTitle}>{item.title}</p>
                <p>{item.body}</p>
              </li>
            ))}
          </ul>
        </section>
      )}
      <div className={styles.grid}>
        {/* Check-in */}
        <section
          className={styles.card}
          aria-labelledby={`${ids}-checkin-title`}
        >
          <div className={styles.cardHead}>
            <div className={styles.titleWrap}>
              <span className={styles.iconBadge} aria-hidden="true">
                <BatteryMedium size={18} strokeWidth={1.8} />
              </span>
              <div>
                <h2 id={`${ids}-checkin-title`} className={styles.sectionTitle}>
                  {showCheckinForm
                    ? c.prompt
                    : c.summary}
                </h2>
                <p className={styles.sectionHint}>
                  {c.checkinHint}
                </p>
              </div>
            </div>
          </div>

          {showCheckinForm ? (
            <>
              <fieldset className={styles.fieldset}>
                <legend id={checkinLegendId} className={styles.legend}>
                  {c.energy}
                </legend>
                <div className={styles.chips}>
                  {ENERGY_OPTIONS.map((option) => (
                    <button
                      key={option}
                      type="button"
                      className={styles.chip}
                      aria-pressed={energy === option}
                      title={c[`${option}Hint`]}
                      onClick={() => setEnergy(option)}
                    >
                      {c[option]}
                    </button>
                  ))}
                </div>
              </fieldset>

              <fieldset className={styles.fieldset}>
                <legend id={moodLegendId} className={styles.legend}>
                  {c.mood}
                </legend>
                <div className={styles.chips}>
                  {MOOD_OPTIONS.map((option) => (
                    <button
                      key={option}
                      type="button"
                      className={styles.chip}
                      aria-pressed={mood === option}
                      onClick={() =>
                        setMood((current) =>
                          current === option ? "" : option,
                        )
                      }
                    >
                      {c[option]}
                    </button>
                  ))}
                </div>
              </fieldset>
              <label className={styles.label}>
                {c.needs}
                <input className={styles.input} maxLength={200} value={needs} onChange={event => setNeeds(event.target.value)} placeholder={c.needsExample} />
              </label>

              <div className={styles.actions}>
                <button
                  type="button"
                  className={styles.button}
                  disabled={!energy || busy !== null}
                  onClick={handleCheckinSave}
                >
                  {busy === "checkin" ? c.saving : c.saveCheckin}
                </button>
                {checkin && checkinOpen ? (
                  <button
                    type="button"
                    className={`${styles.button} ${styles.buttonQuiet}`}
                    onClick={() => setCheckinOpen(false)}
                  >
                    {c.cancel}
                  </button>
                ) : null}
              </div>
            </>
          ) : (
            <>
              <div className={styles.summaryPills}>
                <span className={styles.summaryPill}>
                  {language === "en" ? c[checkin.energy] + " energy" : c.energy + " " + c[checkin.energy].toLocaleLowerCase(language)}
                </span>
                {checkin.mood ? (
                  <span className={styles.summaryPill}>
                    {moodLabel(checkin.mood, language)}
                  </span>
                ) : null}
              </div>
              <p className={styles.disclaimer}>
                {typeof currentNeeds === "string" && currentNeeds ? currentNeeds : c.checkinHintEdit}
              </p>
              <div className={styles.actions}>
                <button
                  type="button"
                  className={`${styles.button} ${styles.buttonQuiet}`}
                  onClick={() => {
                    setEnergy(checkin.energy);
                    setMood(checkin.mood ?? "");
                    setNeeds(typeof currentNeeds === "string" ? currentNeeds : "");
                    setCheckinOpen(true);
                  }}
                >
                  {c.editCheckin}
                </button>
              </div>
            </>
          )}
          {statusFor("checkin")}
        </section>

        {/* Handoff */}
        <section
          className={styles.card}
          aria-labelledby={handoffLabelId}
        >
          <div className={styles.cardHead}>
            <div className={styles.titleWrap}>
              <span className={styles.iconBadge} aria-hidden="true">
                <MessageCircle size={18} strokeWidth={1.8} />
              </span>
              <div>
                <h2 id={handoffLabelId} className={styles.sectionTitle}>
                  {c.leftOff}
                </h2>
                <p className={styles.sectionHint}>
                  {c.handoffHint}
                </p>
              </div>
            </div>
            {handoffs.length > 0 ? (
              <span className={styles.count}>{handoffs.length}</span>
            ) : null}
          </div>

          {handoffs.length === 0 ? (
            <p className={`${styles.empty} ${styles.inlineEmpty}`}>
              {c.handoffEmpty}
            </p>
          ) : (
            <ul className={styles.entryList}>
              {handoffs.map((item) => {
                const member = item.memberId
                  ? members.find((entry) => entry.id === item.memberId)
                  : undefined;
                return (
                  <li key={item.id} className={styles.entry}>
                    <p className={styles.entryTitle}>
                      {displayTitle(item, language) || c.handoff}
                    </p>
                    {item.body ? (
                      <p className={styles.entryBody}>{item.body}</p>
                    ) : null}
                    <div className={styles.entryMeta}>
                      {member ? <span>{member.name}</span> : null}
                      {member && item.date ? <span>·</span> : null}
                      {item.date ? <span>{formatShortDate(item, language)}</span> : null}
                    </div>
                  </li>
                );
              })}
            </ul>
          )}

          <div className={styles.disclosure}>
            <button
              type="button"
              className={`${styles.button} ${styles.buttonQuiet}`}
              aria-expanded={handoffOpen}
              onClick={() => setHandoffOpen((open) => !open)}
            >
              <PenLine size={15} aria-hidden="true" />
              {handoffOpen ? c.closeNote : c.writeNote}
            </button>
            {handoffOpen ? (
              <form
                className={`${styles.form} ${styles.disclosureBody}`}
                onSubmit={handleHandoffSubmit}
              >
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
                      onChange={(event) =>
                        setHandoffMember(event.target.value)
                      }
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
            ) : null}
          </div>
          {statusFor("handoff")}
        </section>

        {/* Timeline */}
        <section
          className={`${styles.card} ${styles.wide}`}
          aria-labelledby={`${ids}-timeline-title`}
        >
          <div className={styles.cardHead}>
            <div className={styles.titleWrap}>
              <span className={styles.iconBadge} aria-hidden="true">
                <CalendarDays size={18} strokeWidth={1.8} />
              </span>
              <div>
                <h2
                  id={`${ids}-timeline-title`}
                  className={styles.sectionTitle}
                >
                  {c.timeline}
                </h2>
                <p className={styles.sectionHint}>
                  {c.timelineHint}
                </p>
              </div>
            </div>
            {timeline.length > 0 ? (
              <span className={styles.count}>{timeline.length}</span>
            ) : null}
          </div>

          {preferences.noPressure ? (
            <p className={styles.quietNote}>
              {c.noPressureHint}
            </p>
          ) : null}

          {timeline.length === 0 ? (
            <p className={`${styles.empty} ${styles.inlineEmpty}`}>
              {c.nothing}
            </p>
          ) : (
            <ol className={styles.timeline}>
              {timeline.map((entry) => (
                <li
                  key={entry.id}
                  className={`${styles.timelineItem} ${
                    entry.kind === "front" ? styles.timelineFront : ""
                  }`}
                >
                  <span className={styles.timelineTime}>
                    {entry.time ?? c.now}
                  </span>
                  <span className={styles.timelineRail} aria-hidden="true">
                    <span className={styles.timelineDot} />
                  </span>
                  <div className={styles.timelineBody}>
                    <p className={styles.timelineTitle}>
                      {entry.label}
                      {entry.done ? " " + c.done : ""}
                    </p>
                    {entry.detail ? (
                      <p className={styles.timelineDetail}>{entry.detail}</p>
                    ) : null}
                    <div className={styles.entryMeta}>
                      <span className={styles.tag}>{entry.kindLabel}</span>
                    </div>
                  </div>
                </li>
              ))}
            </ol>
          )}

          <div className={styles.disclosure}>
            <button
              type="button"
              className={`${styles.button} ${styles.buttonQuiet}`}
              aria-expanded={dayOpen}
              onClick={() => setDayOpen((open) => !open)}
            >
              <Sun size={15} aria-hidden="true" />
              {dayOpen ? c.close : c.addToday}
            </button>
            {dayOpen ? (
              <form
                className={`${styles.form} ${styles.disclosureBody}`}
                onSubmit={handleDaySubmit}
              >
                <div className={`${styles.formRow} ${styles.formRowTwo}`}>
                  <label className={styles.label}>
                    {c.type}
                    <select
                      className={styles.select}
                      value={dayKind}
                      onChange={(event) =>
                        setDayKind(
                          event.target.value as "context" | "task" | "event",
                        )
                      }
                    >
                      <option value="context">{c.context}</option>
                      <option value="task">{c.task}</option>
                      <option value="event">{c.event}</option>
                    </select>
                  </label>
                  <label className={styles.label} id={dayLabelId}>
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
            ) : null}
          </div>
          {statusFor("day")}
        </section>

        {/* Journal / uncertain front / co-awareness */}
        <section
          className={styles.card}
          aria-labelledby={journalLabelId}
        >
          <div className={styles.cardHead}>
            <div className={styles.titleWrap}>
              <span className={styles.iconBadge} aria-hidden="true">
                <NotebookPen size={18} strokeWidth={1.8} />
              </span>
              <div>
                <h2 id={journalLabelId} className={styles.sectionTitle}>
                  {c.diary}
                </h2>
                <p className={styles.sectionHint}>
                  {c.journalHint}
                </p>
              </div>
            </div>
            {journals.length > 0 ? (
              <span className={styles.count}>{journals.length}</span>
            ) : null}
          </div>

          {journals.length === 0 ? (
            <p className={`${styles.empty} ${styles.inlineEmpty}`}>
              {c.journalEmpty}
            </p>
          ) : (
            <ul className={styles.entryList}>
              {journals.map((item) => (
                <li key={item.id} className={styles.entry}>
                  <p className={styles.entryTitle}>
                    {displayTitle(item, language) || c.diary}
                  </p>
                  {item.body ? (
                    <p className={styles.entryBody}>{item.body}</p>
                  ) : null}
                  <div className={styles.entryMeta}>
                    {item.extra.uncertain === true ? (
                      <span className={styles.tag}>{c.uncertain}</span>
                    ) : null}
                    {item.extra.coAware === true ? (
                      <span className={`${styles.tag} ${styles.tagQuiet}`}>
                        {c.aware}
                      </span>
                    ) : null}
                    <span>{formatShortDate(item, language)}</span>
                  </div>
                </li>
              ))}
            </ul>
          )}

          <p className={styles.disclaimer}>
            {c.independent}
          </p>

          <div className={styles.disclosure}>
            <button
              type="button"
              className={`${styles.button} ${styles.buttonQuiet}`}
              aria-expanded={journalOpen}
              onClick={() => setJournalOpen((open) => !open)}
            >
              <NotebookPen size={15} aria-hidden="true" />
              {journalOpen ? c.closeJournal : c.writeJournal}
            </button>
            {journalOpen ? (
              <form
                className={`${styles.form} ${styles.disclosureBody}`}
                onSubmit={handleJournalSubmit}
              >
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
                    onChange={(event) =>
                      setJournalUncertain(event.target.checked)
                    }
                  />
                  <span>{c.uncertainDetail}</span>
                </label>
                <label className={styles.checkRow}>
                  <input
                    type="checkbox"
                    checked={journalCoAware}
                    onChange={(event) =>
                      setJournalCoAware(event.target.checked)
                    }
                  />
                  <span>{c.awareDetail}</span>
                </label>
                <p className={styles.disclaimer}>
                  {c.noChange}
                </p>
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
            ) : null}
          </div>
          {statusFor("journal")}
        </section>

        {/* Preferences */}
        <section
          className={`${styles.card} ${styles.prefsCard}`}
          aria-labelledby={`${ids}-prefs-title`}
        >
          <div className={styles.prefsHead}>
            <span className={styles.iconBadge} aria-hidden="true">
              <SlidersHorizontal size={18} strokeWidth={1.8} />
            </span>
            <div>
              <h2 id={`${ids}-prefs-title`} className={styles.sectionTitle}>
                {c.preferences}
              </h2>
              <p className={styles.sectionHint}>
                {c.prefsHint}
              </p>
            </div>
          </div>

          <div className={styles.prefsList}>
            <label className={styles.switchRow}>
              <span className={styles.switchText}>
                <span className={styles.switchTitle}>{c.lowStim}</span>
                <span className={styles.switchHint}>
                  {c.lowStimHint}
                </span>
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
                <span className={styles.switchHint}>
                  {c.noCounts}
                </span>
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

          <p className={styles.disclaimer}>
            <CloudSun size={14} aria-hidden="true" /> {c.prefsDetail}
          </p>

          {statusFor("prefs")}
        </section>
      </div>

      <p className={styles.srOnly} aria-live="polite">
        {preferences.lowStim ? c.lowActive : ""}
        {preferences.noPressure ? " " + c.noPressureActive : ""}
      </p>
    </div>
  );
}
