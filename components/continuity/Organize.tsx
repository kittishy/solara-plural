"use client";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { panelCopy, panelLabels } from "./WorldsCopy";

import { displayTitle } from "./today-i18n";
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
  event: ["newEvent", "nextEvent", "eventHint"],
  task: ["newTask", "taskPrompt", "taskHint"],
  agreement: ["newAgreement", "agreementPrompt", "agreementHint"],
  inventory: ["newItem", "itemPrompt", "itemHint"],
  wish: ["newWish", "wishPrompt", "wishHint"],
  library: ["add", "references", "libraryHint"],
  diary: ["write", "pageToday", "diaryHint"],
} as const;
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
  const { language } = useLanguage();
  const tr = panelCopy(language);

  const [kind, change] = useState<h.OrganizeKind>("event");
  const records = useRecords(props);
  const entries = props.items.filter((item) => item.kind === kind);
  const [add, empty, hint] = prompts[kind].map(tr);
  const Icon = icons[kind];
  const today = todayIso();
  const groups = () => {
    if (kind === "task") {
      const grouped = h.groupTasks(entries);
      return h.statuses.map((status) => ({
        label: h.taskStatusLabel(status, language),
        items: grouped[status],
      }));
    }
    if (kind === "event")
      return h.groupAgenda(entries, today, language).map((g) => ({
        ...g,
        label:
          g.date && g.date.slice(0, 4) !== today.slice(0, 4)
            ? formatLongDate(g.date, language)
            : g.label,
      }));
    if (kind === "inventory")
      return h
        .groupInventory(entries, language)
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
        {kind === "event" && time && (
          <strong>{h.localizedTime(time, language)}</strong>
        )}
        <h4>
          {done ? (
            <s>{displayTitle(item, language)}</s>
          ) : (
            displayTitle(item, language)
          )}
        </h4>
        {item.memberId && (
          <small>
            {kind === "diary"
              ? tr("by") + " "
              : kind === "event" || kind === "task"
                ? tr("assigned") + " "
                : ""}
            {memberName(props.members, item.memberId, language)}
          </small>
        )}
        {kind !== "event" && item.date && (
          <small>
            {kind === "agreement"
              ? tr("reviewOn") + " "
              : kind === "task"
                ? tr("due") + " "
                : ""}
            {formatLongDate(item.date, language)}
          </small>
        )}
        {kind === "wish" && (
          <small>
            {tr("priority")}{" "}
            {tr(h.priorities[h.readWishPriority(extra)]).toLowerCase()}
          </small>
        )}
        {kind === "library" && author && <small>{author}</small>}
        {item.body && <p>{item.body}</p>}
        {link && url && (
          <a href={url} rel="noopener noreferrer" target="_blank">
            {tr("open")} {linkHostname(url)}
          </a>
        )}
        {kind === "inventory" && (
          <div className={s.row}>
            <button
              disabled={!quantity || records.pending}
              aria-label={tr("less") + " " + displayTitle(item, language)}
              onClick={() => patch(h.adjustQuantity(extra, -1))}
            >
              <Minus size={18} />
            </button>
            <strong aria-live="polite">
              {quantity} {extraString(extra, "unit")}
            </strong>
            <button
              disabled={records.pending}
              aria-label={tr("more") + " " + displayTitle(item, language)}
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
                    ? tr("later")
                    : v === "doing"
                      ? tr("start")
                      : tr("finish")}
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
              {done ? tr("reopen") : tr("done")}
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
              {tr(h.books[h.readBookStatus(extra)])}
            </button>
          )}
        </Actions>
      </article>
    );
  }
  return (
    <Section
      title={tr("organize")}
      subtitle={tr("organizeSub")}
      icon={ClipboardList}
      kind={kind}
      options={panelLabels(labels, language)}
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
              <p className={s.muted}>{tr("emptyTasks")}</p>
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
  const { language } = useLanguage();
  const tr = panelCopy(language);

  const [d, set] = useState(() =>
    h.emptyOrganizeDraft(kind, todayIso(), records.editing ?? undefined),
  );
  const patch = (updates: Partial<h.OrganizeDraft>) =>
    set({ ...d, ...updates });
  function submit() {
    const error = h.validateOrganizeDraft(kind, d, language)[0];
    if (error) return error;
    const input = h.buildOrganizeInput(kind, d, language);
    if (kind === "task")
      input.extra = { ...input.extra, done: d.status === "done" };
    return input;
  }
  return (
    <Editor
      title={
        records.editing
          ? tr("editing") + " " + tr(labels[kind])
          : tr(prompts[kind][0])
      }
      records={records}
      submit={submit}
    >
      <label>
        {tr("title")} {kind === "diary" && tr("optional")}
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
            {tr("where")}
            <input
              required
              maxLength={150}
              value={d.location}
              onChange={(e) => patch({ location: e.target.value })}
            />
          </label>
          <label>
            {tr("quantity")}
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
            {tr("unit")}
            <input
              maxLength={64}
              placeholder={tr("boxes")}
              value={d.unit}
              onChange={(e) => patch({ unit: e.target.value })}
            />
          </label>
        </>
      )}
      {kind === "library" && (
        <>
          <label>
            {tr("author")}
            <input
              maxLength={200}
              value={d.author}
              onChange={(e) => patch({ author: e.target.value })}
            />
          </label>
          <label>
            {tr("reading")}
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
                  {tr(label)}
                </option>
              ))}
            </select>
          </label>
        </>
      )}
      {kind === "wish" && (
        <label>
          {tr("priority")}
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
                {tr(label)}
              </option>
            ))}
          </select>
        </label>
      )}
      {(kind === "library" || kind === "wish") && (
        <label>
          {tr("link")}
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
          {tr("stage")}
          <select
            value={d.status}
            onChange={(e) =>
              patch({ status: e.target.value as h.OrganizeDraft["status"] })
            }
          >
            {h.statuses.map((v) => (
              <option value={v} key={v}>
                {h.taskStatusLabel(v, language)}
              </option>
            ))}
          </select>
        </label>
      )}
      {["event", "diary", "task", "agreement"].includes(kind) && (
        <label>
          {kind === "agreement"
            ? tr("review")
            : kind === "task"
              ? tr("deadline")
              : tr("date")}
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
          {tr("localTime")}
          <input
            type="time"
            value={d.time}
            onChange={(e) => patch({ time: e.target.value })}
          />
        </label>
      )}
      <label>
        {kind === "diary"
          ? tr("happened")
          : kind === "agreement"
            ? tr("agreed")
            : tr("details")}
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
            ? tr("writer")
            : kind === "task" || kind === "event"
              ? tr("owner")
              : tr("whose")
        }
      />
    </Editor>
  );
}
