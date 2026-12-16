"use client";
import { useState } from "react";
import {
  BookOpen,
  CalendarDays,
  Boxes,
  ClipboardList,
  Heart,
  Library,
  NotebookPen,
  Handshake,
  Plus,
  Minus,
} from "lucide-react";
import type { PanelProps, RecordItem } from "./types";
import * as h from "./organize-helpers";
import { todayIso, formatLongDate } from "./continuity-format";
import { Stationery } from "./WorldsArt";
import { extraString, memberName, linkHostname } from "./Worlds.helpers";
import {
  Actions,
  Editor,
  MemberField,
  Section,
  useRecords,
} from "./WorldsPanels";
import s from "./WorldsPanels.module.css";

const labels = h.organizeLabels;
const prompts = {
  event: [
    "Novo evento",
    "O próximo compromisso",
    "Anote a data, o horário e quem pode acompanhar.",
  ],
  task: [
    "Nova tarefa",
    "Por onde começar?",
    "Anote uma tarefa e mova entre as etapas quando quiser.",
  ],
  agreement: [
    "Novo acordo",
    "Combinados do sistema",
    "Escrevam uma decisão e escolham uma data para revê-la.",
  ],
  inventory: [
    "Novo item",
    "Onde ficou?",
    "Registre um objeto e o lugar onde foi guardado.",
  ],
  wish: [
    "Novo desejo",
    "O que vocês gostariam de realizar?",
    "Guarde um desejo individual ou de todo o sistema.",
  ],
  library: [
    "Adicionar",
    "Leituras e referências",
    "Guarde livros, links e guias úteis para o dia a dia.",
  ],
  diary: [
    "Escrever",
    "Uma página para hoje",
    "Registre um acontecimento ou como foi o dia.",
  ],
};
const icons = {
  event: CalendarDays,
  task: ClipboardList,
  agreement: Handshake,
  inventory: Boxes,
  wish: Heart,
  library: Library,
  diary: NotebookPen,
};

export default function Organize(props: PanelProps) {
  const [kind, change] = useState<h.OrganizeKind>("event");
  const records = useRecords(props);
  const entries = props.items.filter((item) => item.kind === kind);
  const [add, empty, hint] = prompts[kind];
  const Icon = icons[kind];
  const today = todayIso();
  const groups = () => {
    if (kind === "task") {
      const grouped = h.groupTasks(entries);
      return h.statuses.map((status) => ({
        label: h.taskStatusLabel(status),
        items: grouped[status],
      }));
    }
    if (kind === "event")
      return h.groupAgenda(entries, today).map((g) => ({
        ...g,
        label:
          g.date && g.date.slice(0, 4) !== today.slice(0, 4)
            ? formatLongDate(g.date)
            : g.label,
      }));
    if (kind === "inventory")
      return h
        .groupInventory(entries)
        .map((g) => ({ label: g.location, items: g.items }));
    return [
      {
        label: "",
        items:
          kind === "diary"
            ? h.sortDiary(entries)
            : kind === "wish"
              ? h.sortWishes(entries)
              : entries,
      },
    ];
  };
  function card(item: RecordItem) {
    const { extra } = item;
    const url = h.readUrl(extra);
    const status = h.readTaskStatus(item);
    const quantity = h.readQuantity(extra);
    const author = extraString(extra, "author");
    const time = extraString(extra, "time");
    const link = kind === "wish" || kind === "library";
    const done =
      kind === "task"
        ? status === "done"
        : kind === "wish" && h.isWishDone(extra);
    const patch = (updates: RecordItem["extra"]) =>
      void records.patch(item, updates);
    return (
      <article key={item.id} className={s.card}>
        {kind === "event" && time && <strong>{time}</strong>}
        <h4>{done ? <s>{item.title}</s> : item.title}</h4>
        {item.memberId && (
          <small>
            {kind === "diary"
              ? "Por "
              : kind === "event" || kind === "task"
                ? "Responsável · "
                : ""}
            {memberName(props.members, item.memberId)}
          </small>
        )}
        {kind !== "event" && item.date && (
          <small>
            {kind === "agreement"
              ? "Revisar em "
              : kind === "task"
                ? "Prazo · "
                : ""}
            {formatLongDate(item.date)}
          </small>
        )}
        {kind === "wish" && (
          <small>
            Prioridade {h.priorities[h.readWishPriority(extra)].toLowerCase()}
          </small>
        )}
        {kind === "library" && author && <small>{author}</small>}
        {item.body && <p>{item.body}</p>}
        {link && url && (
          <a href={url} rel="noopener noreferrer" target="_blank">
            Abrir {linkHostname(url)}
          </a>
        )}
        {kind === "inventory" && (
          <div className={s.row}>
            <button
              disabled={!quantity || records.pending}
              aria-label={"Diminuir quantidade de " + item.title}
              onClick={() => patch(h.adjustQuantity(extra, -1))}
            >
              <Minus size={18} />
            </button>
            <strong aria-live="polite">
              {quantity} {extraString(extra, "unit")}
            </strong>
            <button
              disabled={records.pending}
              aria-label={"Aumentar quantidade de " + item.title}
              onClick={() => patch(h.adjustQuantity(extra, 1))}
            >
              <Plus size={18} />
            </button>
          </div>
        )}
        {kind === "task" && (
          <div className={s.row}>
            {h.statuses
              .filter((v) => v !== status)
              .map((v) => (
                <button
                  key={v}
                  disabled={records.pending}
                  onClick={() => patch({ status: v, done: v === "done" })}
                >
                  {v === "todo"
                    ? "Retomar depois"
                    : v === "doing"
                      ? "Começar"
                      : "Concluir"}
                </button>
              ))}
          </div>
        )}
        <Actions records={records} item={item}>
          {kind === "wish" && (
            <button
              disabled={records.pending}
              onClick={() => patch(h.toggleWishDone(extra))}
            >
              {done ? "Reabrir" : "Realizado"}
            </button>
          )}
          {kind === "library" && (
            <button
              disabled={records.pending}
              onClick={() =>
                patch({ status: h.nextBookStatus(h.readBookStatus(extra)) })
              }
            >
              <BookOpen size={16} />
              {h.books[h.readBookStatus(extra)]}
            </button>
          )}
        </Actions>
      </article>
    );
  }
  return (
    <Section
      title="Organização"
      subtitle="A rotina do sistema, no seu ritmo."
      icon={ClipboardList}
      kind={kind}
      options={labels}
      add={add}
      change={change}
      records={records}
    >
      {!entries.length ? (
        <div className={s.empty}>
          {kind === "event" ? (
            <Stationery calendar />
          ) : (
            <Icon size={32} aria-hidden />
          )}
          <h3>{empty}</h3>
          <p>{hint}</p>
        </div>
      ) : (
        groups().map((group, index) => (
          <section key={index} className={s.stack}>
            {group.label && <h3>{group.label}</h3>}
            {group.items.length ? (
              <div className={s.grid}>{group.items.map(card)}</div>
            ) : (
              <p className={s.muted}>Sem tarefas nesta etapa.</p>
            )}
          </section>
        ))
      )}
      {records.editing !== undefined && (
        <Compose kind={kind} records={records} members={props.members} />
      )}
    </Section>
  );
}
function Compose({
  kind,
  records,
  members,
}: {
  kind: h.OrganizeKind;
  records: ReturnType<typeof useRecords>;
  members: PanelProps["members"];
}) {
  const [d, set] = useState(() =>
    h.emptyOrganizeDraft(kind, todayIso(), records.editing ?? undefined),
  );
  const patch = (updates: Partial<h.OrganizeDraft>) =>
    set({ ...d, ...updates });
  function submit() {
    const error = h.validateOrganizeDraft(kind, d)[0];
    if (error) return error;
    const input = h.buildOrganizeInput(kind, d);
    if (kind === "task")
      input.extra = { ...input.extra, done: d.status === "done" };
    return input;
  }
  return (
    <Editor
      title={records.editing ? "Editar · " + labels[kind] : prompts[kind][0]}
      records={records}
      submit={submit}
    >
      <label>
        Título {kind === "diary" && "(opcional)"}
        <input
          maxLength={200}
          required={kind !== "diary"}
          value={d.title}
          onChange={(e) => patch({ title: e.target.value })}
        />
      </label>
      {kind === "inventory" && (
        <>
          <label>
            Onde fica?
            <input
              required
              maxLength={150}
              value={d.location}
              onChange={(e) => patch({ location: e.target.value })}
            />
          </label>
          <label>
            Quantidade
            <input
              type="number"
              min={0}
              step={1}
              required
              value={Number.isNaN(d.quantity) ? "" : d.quantity}
              onChange={(e) => patch({ quantity: e.target.valueAsNumber })}
            />
          </label>
          <label>
            Unidade
            <input
              maxLength={64}
              placeholder="Ex. caixas"
              value={d.unit}
              onChange={(e) => patch({ unit: e.target.value })}
            />
          </label>
        </>
      )}
      {kind === "library" && (
        <>
          <label>
            Autoria
            <input
              maxLength={200}
              value={d.author}
              onChange={(e) => patch({ author: e.target.value })}
            />
          </label>
          <label>
            Leitura
            <select
              value={d.bookStatus}
              onChange={(e) =>
                patch({
                  bookStatus: h.readBookStatus({ status: e.target.value }),
                })
              }
            >
              {Object.entries(h.books).map(([id, label]) => (
                <option key={id} value={id}>
                  {label}
                </option>
              ))}
            </select>
          </label>
        </>
      )}
      {kind === "wish" && (
        <label>
          Prioridade
          <select
            value={d.priority}
            onChange={(e) =>
              patch({
                priority: h.readWishPriority({ priority: e.target.value }),
              })
            }
          >
            {Object.entries(h.priorities).map(([id, label]) => (
              <option key={id} value={id}>
                {label}
              </option>
            ))}
          </select>
        </label>
      )}
      {(kind === "library" || kind === "wish") && (
        <label>
          Link (opcional)
          <input
            type="url"
            maxLength={1800}
            value={d.url}
            onChange={(e) => patch({ url: e.target.value })}
          />
        </label>
      )}
      {kind === "task" && (
        <label>
          Etapa
          <select
            value={d.status}
            onChange={(e) =>
              patch({ status: e.target.value as h.OrganizeDraft["status"] })
            }
          >
            {h.statuses.map((v) => (
              <option value={v} key={v}>
                {h.taskStatusLabel(v)}
              </option>
            ))}
          </select>
        </label>
      )}
      {["event", "diary", "task", "agreement"].includes(kind) && (
        <label>
          {kind === "agreement"
            ? "Revisar em (opcional)"
            : kind === "task"
              ? "Prazo (opcional)"
              : "Data"}
          <input
            type="date"
            required={kind === "event" || kind === "diary"}
            value={d.date}
            onChange={(e) => patch({ date: e.target.value })}
          />
        </label>
      )}
      {kind === "event" && (
        <label>
          Horário local (opcional)
          <input
            type="time"
            value={d.time}
            onChange={(e) => patch({ time: e.target.value })}
          />
        </label>
      )}
      <label>
        {kind === "diary"
          ? "O que aconteceu?"
          : kind === "agreement"
            ? "O que foi combinado?"
            : "Detalhes (opcional)"}
        <textarea
          rows={4}
          maxLength={20000}
          required={kind === "diary" || kind === "agreement"}
          value={d.body}
          onChange={(e) => patch({ body: e.target.value })}
        />
      </label>
      <MemberField
        members={members}
        value={d.memberId}
        onChange={(memberId) => patch({ memberId })}
        label={
          kind === "diary"
            ? "Quem escreveu?"
            : kind === "task" || kind === "event"
              ? "Responsável"
              : "De quem?"
        }
      />
    </Editor>
  );
}
