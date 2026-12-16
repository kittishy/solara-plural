"use client";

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
  ENERGY_LABEL, ENERGY_OPTIONS, MOOD_OPTIONS, buildTimeline, effectiveDayKey,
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
  const activeNames = memberNames(frontIds, members);
  const timeline = buildTimeline(items, frontIds, members, now);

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
      setFeedback({ target: key.split("-")[0], tone: "error", text: messageFromError(error) });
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
          title: handoffTitle.trim() || "Recado de passagem",
          body,
          memberId: handoffMember || null,
          date: todayKey,
          extra: {},
        });
        setHandoffTitle("");
        setHandoffBody("");
        setHandoffMember("");
        setHandoffOpen(false);
      },
      "Recado guardado para quem vier depois.",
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
            title: todayCheckinItem.title || "Check-in de hoje",
            date: todayCheckinItem.date ?? todayKey,
            extra,
          });
        } else {
          await create({
            kind: "checkin",
            title: "Check-in de hoje",
            date: todayKey,
            extra,
          });
        }
        setCheckinOpen(false);
      },
      "Check-in guardado.",
    );
  }

  function handleJournalSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const body = journalBody.trim();
    if (!body) return;
    const title = journalUncertain
      ? "Frente incerta"
      : journalCoAware
        ? "Co-consciência"
        : "Diário do dia";
    void run(
      "journal",
      async () => {
        await create({
          kind: journalUncertain ? "uncertain" : journalCoAware ? "aware" : "diary",
          title,
          body,
          date: todayKey,
          extra: {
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
      "Registro guardado.",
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
      "Adicionado ao dia.",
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
            title: "Preferências",
            date: todayKey,
            extra,
          });
        }
      },
      "Preferências atualizadas.",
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

        <p className={styles.dateLine}>{formatLongDate(now)}</p>
        <h2 id={`${ids}-hero-title`} className={styles.greeting}>
          {activeNames.length > 0
            ? `Um dia de cada vez, ${activeNames.length > 1 ? joinNames(activeNames) : activeNames[0]}.`
            : "Um dia de cada vez."}
        </h2>
        <p className={styles.message}>
          {frontMessage(activeNames, checkin, preferences)}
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
              Frente não marcada
            </p>
          )}
        </div>
      </section>

      {conditional.length > 0 && (
        <section className={styles.card}>
          <h2 className={styles.sectionTitle}>Recados para quem está na frente</h2>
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
                    ? "Como você chega hoje?"
                    : "Seu check-in de hoje"}
                </h2>
                <p className={styles.sectionHint}>
                  Energia, humor e necessidades.
                </p>
              </div>
            </div>
          </div>

          {showCheckinForm ? (
            <>
              <fieldset className={styles.fieldset}>
                <legend id={checkinLegendId} className={styles.legend}>
                  Energia
                </legend>
                <div className={styles.chips}>
                  {ENERGY_OPTIONS.map((option) => (
                    <button
                      key={option.value}
                      type="button"
                      className={styles.chip}
                      aria-pressed={energy === option.value}
                      title={option.hint}
                      onClick={() => setEnergy(option.value)}
                    >
                      {option.label}
                    </button>
                  ))}
                </div>
              </fieldset>

              <fieldset className={styles.fieldset}>
                <legend id={moodLegendId} className={styles.legend}>
                  Humor (opcional)
                </legend>
                <div className={styles.chips}>
                  {MOOD_OPTIONS.map((option) => (
                    <button
                      key={option.value}
                      type="button"
                      className={styles.chip}
                      aria-pressed={mood === option.value}
                      onClick={() =>
                        setMood((current) =>
                          current === option.value ? "" : option.value,
                        )
                      }
                    >
                      {option.label}
                    </button>
                  ))}
                </div>
              </fieldset>
              <label className={styles.label}>
                Do que você precisa agora? (opcional)
                <input className={styles.input} maxLength={200} value={needs} onChange={event => setNeeds(event.target.value)} placeholder="Ex. alguns minutos de silêncio" />
              </label>

              <div className={styles.actions}>
                <button
                  type="button"
                  className={styles.button}
                  disabled={!energy || busy !== null}
                  onClick={handleCheckinSave}
                >
                  {busy === "checkin" ? "Guardando…" : "Guardar check-in"}
                </button>
                {checkin && checkinOpen ? (
                  <button
                    type="button"
                    className={`${styles.button} ${styles.buttonQuiet}`}
                    onClick={() => setCheckinOpen(false)}
                  >
                    Cancelar
                  </button>
                ) : null}
              </div>
            </>
          ) : (
            <>
              <div className={styles.summaryPills}>
                <span className={styles.summaryPill}>
                  Energia {ENERGY_LABEL[checkin.energy]}
                </span>
                {checkin.mood ? (
                  <span className={styles.summaryPill}>
                    {moodLabel(checkin.mood)}
                  </span>
                ) : null}
              </div>
              <p className={styles.disclaimer}>
                {typeof currentNeeds === "string" && currentNeeds ? currentNeeds : "Você pode mudar de ideia ao longo do dia."}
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
                  Atualizar check-in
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
                  Onde paramos
                </h2>
                <p className={styles.sectionHint}>
                  Contexto e recados para quem chegar depois.
                </p>
              </div>
            </div>
            {handoffs.length > 0 ? (
              <span className={styles.count}>{handoffs.length}</span>
            ) : null}
          </div>

          {handoffs.length === 0 ? (
            <p className={`${styles.empty} ${styles.inlineEmpty}`}>
              Deixe aqui o que estava fazendo e qual seria o próximo passo.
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
                      {item.title || "Recado de passagem"}
                    </p>
                    {item.body ? (
                      <p className={styles.entryBody}>{item.body}</p>
                    ) : null}
                    <div className={styles.entryMeta}>
                      {member ? <span>{member.name}</span> : null}
                      {member && item.date ? <span>·</span> : null}
                      {item.date ? <span>{formatShortDate(item)}</span> : null}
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
              {handoffOpen ? "Fechar recado" : "Deixar um recado"}
            </button>
            {handoffOpen ? (
              <form
                className={`${styles.form} ${styles.disclosureBody}`}
                onSubmit={handleHandoffSubmit}
              >
                <label className={styles.label}>
                  Título (opcional)
                  <input
                    className={styles.input}
                    value={handoffTitle}
                    onChange={(event) => setHandoffTitle(event.target.value)}
                    placeholder="Ex.: Consulta remarcada"
                    maxLength={120}
                  />
                </label>
                <label className={styles.label}>
                  O que fica para depois?
                  <textarea
                    className={styles.textarea}
                    value={handoffBody}
                    onChange={(event) => setHandoffBody(event.target.value)}
                    placeholder="Contexto, combinados, o que não esquecer…"
                    required
                    maxLength={4000}
                  />
                </label>
                {members.length > 0 ? (
                  <label className={styles.label}>
                    Para quem? (opcional)
                    <select
                      className={styles.select}
                      value={handoffMember}
                      onChange={(event) =>
                        setHandoffMember(event.target.value)
                      }
                    >
                      <option value="">Qualquer pessoa do sistema</option>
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
                    {busy === "handoff" ? "Guardando…" : "Guardar recado"}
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
                  O dia de hoje
                </h2>
                <p className={styles.sectionHint}>
                  Frente, notas, tarefas e eventos de hoje.
                </p>
              </div>
            </div>
            {timeline.length > 0 ? (
              <span className={styles.count}>{timeline.length}</span>
            ) : null}
          </div>

          {preferences.noPressure ? (
            <p className={styles.quietNote}>
              Sem pressão. Registre apenas o que quiser.
            </p>
          ) : null}

          {timeline.length === 0 ? (
            <p className={`${styles.empty} ${styles.inlineEmpty}`}>
              Nada marcado para hoje. O dia pode ficar em branco.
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
                    {entry.time ?? "agora"}
                  </span>
                  <span className={styles.timelineRail} aria-hidden="true">
                    <span className={styles.timelineDot} />
                  </span>
                  <div className={styles.timelineBody}>
                    <p className={styles.timelineTitle}>
                      {entry.label}
                      {entry.done ? " · feito" : ""}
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
              {dayOpen ? "Fechar" : "Adicionar ao dia"}
            </button>
            {dayOpen ? (
              <form
                className={`${styles.form} ${styles.disclosureBody}`}
                onSubmit={handleDaySubmit}
              >
                <div className={`${styles.formRow} ${styles.formRowTwo}`}>
                  <label className={styles.label}>
                    Tipo
                    <select
                      className={styles.select}
                      value={dayKind}
                      onChange={(event) =>
                        setDayKind(
                          event.target.value as "context" | "task" | "event",
                        )
                      }
                    >
                      <option value="context">Contexto</option>
                      <option value="task">Tarefa</option>
                      <option value="event">Evento</option>
                    </select>
                  </label>
                  <label className={styles.label} id={dayLabelId}>
                    Título
                    <input
                      className={styles.input}
                      value={dayTitle}
                      onChange={(event) => setDayTitle(event.target.value)}
                      placeholder="Ex.: Caminhar 10 minutos"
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
                    {busy === "day" ? "Adicionando…" : "Adicionar ao dia"}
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
                  Diário do dia
                </h2>
                <p className={styles.sectionHint}>
                  Frente incerta e co-consciência, se fizer sentido registrar.
                </p>
              </div>
            </div>
            {journals.length > 0 ? (
              <span className={styles.count}>{journals.length}</span>
            ) : null}
          </div>

          {journals.length === 0 ? (
            <p className={`${styles.empty} ${styles.inlineEmpty}`}>
              Sem registros hoje. É opcional — escreva só se ajudar.
            </p>
          ) : (
            <ul className={styles.entryList}>
              {journals.map((item) => (
                <li key={item.id} className={styles.entry}>
                  <p className={styles.entryTitle}>
                    {item.title || "Diário do dia"}
                  </p>
                  {item.body ? (
                    <p className={styles.entryBody}>{item.body}</p>
                  ) : null}
                  <div className={styles.entryMeta}>
                    {item.extra.uncertain === true ? (
                      <span className={styles.tag}>Frente incerta</span>
                    ) : null}
                    {item.extra.coAware === true ? (
                      <span className={`${styles.tag} ${styles.tagQuiet}`}>
                        Co-consciência
                      </span>
                    ) : null}
                    <span>{formatShortDate(item)}</span>
                  </div>
                </li>
              ))}
            </ul>
          )}

          <p className={styles.disclaimer}>
            Este registro é seu e não altera a frente real.
          </p>

          <div className={styles.disclosure}>
            <button
              type="button"
              className={`${styles.button} ${styles.buttonQuiet}`}
              aria-expanded={journalOpen}
              onClick={() => setJournalOpen((open) => !open)}
            >
              <NotebookPen size={15} aria-hidden="true" />
              {journalOpen ? "Fechar diário" : "Escrever no diário"}
            </button>
            {journalOpen ? (
              <form
                className={`${styles.form} ${styles.disclosureBody}`}
                onSubmit={handleJournalSubmit}
              >
                <label className={styles.label}>
                  O que você percebe agora?
                  <textarea
                    className={styles.textarea}
                    value={journalBody}
                    onChange={(event) => setJournalBody(event.target.value)}
                    placeholder="Sem compromisso de conclusão…"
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
                  <span>Frente incerta (não sei quem está por perto)</span>
                </label>
                <label className={styles.checkRow}>
                  <input
                    type="checkbox"
                    checked={journalCoAware}
                    onChange={(event) =>
                      setJournalCoAware(event.target.checked)
                    }
                  />
                  <span>Percebi co-consciência / mais de uma presença</span>
                </label>
                <p className={styles.disclaimer}>
                  Isto não altera a frente real do sistema.
                </p>
                <div className={styles.actions}>
                  <button
                    type="submit"
                    className={styles.button}
                    disabled={!journalBody.trim() || busy === "journal"}
                  >
                    {busy === "journal" ? "Guardando…" : "Registrar"}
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
                Preferências
              </h2>
              <p className={styles.sectionHint}>
                Os ajustes ficam salvos para o sistema.
              </p>
            </div>
          </div>

          <div className={styles.prefsList}>
            <label className={styles.switchRow}>
              <span className={styles.switchText}>
                <span className={styles.switchTitle}>Baixo estímulo</span>
                <span className={styles.switchHint}>
                  Menos movimento e efeitos visuais.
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
                <span className={styles.switchTitle}>Sem pressão</span>
                <span className={styles.switchHint}>
                  Esconde contagens e cobranças do dia.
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
            <CloudSun size={14} aria-hidden="true" /> As preferências ficam
            salvas neste sistema e podem ser mudadas a qualquer hora.
          </p>

          {statusFor("prefs")}
        </section>
      </div>

      <p className={styles.srOnly} aria-live="polite">
        {preferences.lowStim ? "Modo baixo estímulo ativo." : ""}
        {preferences.noPressure ? " Modo sem pressão ativo." : ""}
      </p>
    </div>
  );
}
