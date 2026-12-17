"use client";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { panelCopy, panelLabels } from "./WorldsCopy";

import { useRef, useState, useEffect, type PointerEvent } from "react";
import { Pin, ChevronDown } from "lucide-react";
import type { PanelProps, RecordItem } from "./types";
import {
  Actions,
  Editor,
  MemberField,
  Section,
  useRecords,
} from "./WorldsPanels";
import {
  memberName,
  themeStyle,
  themeForItem,
  WORLD_THEMES,
} from "./Worlds.helpers";
import * as m from "./messages-helpers";
import { todayIso } from "./continuity-format";
import { LocalizedLink as Link } from "@/components/navigation/LocalizedLink";
import { Stationery } from "./WorldsArt";
import s from "./WorldsPanels.module.css";
import c from "./Messages.module.css";

const labels = {
  letter: "letters",
  board: "board",
  poll: "polls",
  thanks: "thanks",
  conditional: "onFront",
} as const;
const add = {
  letter: "newLetter",
  board: "newNotice",
  poll: "newPoll",
  thanks: "sayThanks",
  conditional: "newMessage",
} as const;
const hints = {
  letter: "lettersHint",
  board: "boardHint",
  poll: "pollsHint",
  thanks: "thanksHint",
  conditional: "onFrontHint",
} as const;

function StampIcon() {
  return (
    <svg
      aria-hidden
      width="56"
      height="45"
      className={c.stamp}
      viewBox="0 0 56 45"
      fill="none"
    >
      <path
        d="M3 6H53V39H3Z"
        fill="var(--theme-soft)"
        stroke="var(--theme-accent)"
        strokeWidth="1.3"
      />
      <path
        d="M3 6 28 25 53 6M3 39 22 21M53 39 34 21"
        stroke="var(--theme-accent)"
        strokeWidth="1.3"
      />
      <circle cx="28" cy="24" r="7.5" fill="var(--theme-accent)" />
      <path
        d="M28 18q0 6 6 6-6 0-6 6 0-6-6-6 6 0 6-6"
        fill="var(--theme-soft)"
      />
    </svg>
  );
}
function Sketch({
  initial,
  onChange,
}: {
  initial: string | null;
  onChange: (s: string | null) => void;
}) {
  const { language } = useLanguage();
  const tr = panelCopy(language);

  const canvas = useRef<HTMLCanvasElement>(null);
  const active = useRef<number | null>(null);
  useEffect(() => {
    const node = canvas.current;
    if (!initial || !node) return;
    const image = new Image();
    image.onload = () =>
      node.getContext("2d")?.drawImage(image, 0, 0, node.width, node.height);
    image.src = initial;
    return () => {
      image.onload = null;
    };
  }, [initial]);
  function draw(e: PointerEvent<HTMLCanvasElement>) {
    const node = e.currentTarget,
      ctx = node.getContext("2d");
    if (!ctx) return;
    const rect = node.getBoundingClientRect();
    const x = ((e.clientX - rect.left) * node.width) / rect.width,
      y = ((e.clientY - rect.top) * node.height) / rect.height;
    if (e.type === "pointerdown") {
      active.current = e.pointerId;
      node.setPointerCapture(e.pointerId);
      ctx.strokeStyle = "#644887";
      ctx.lineWidth = 2;
      ctx.lineCap = "round";
      ctx.beginPath();
      ctx.moveTo(x - 0.1, y);
    }
    if (e.pointerId !== active.current) return;
    ctx.lineTo(x, y);
    ctx.stroke();
    ctx.beginPath();
    ctx.moveTo(x, y);
  }
  function finish() {
    const node = canvas.current;
    if (!node) return;
    active.current = null;
    // Monochrome raster is reduced until it fits the API extra-string limit.
    const thumb = document.createElement("canvas");
    let image: string;
    let width = node.width;
    do {
      thumb.width = width;
      thumb.height = width / 2;
      thumb.getContext("2d")?.drawImage(node, 0, 0, width, width / 2);
      image = thumb.toDataURL("image/png");
      width = Math.floor(width / 2);
    } while (image.length > 4000 && width > 0);
    onChange(image);
  }
  return (
    <details>
      <summary>{tr("draw")}</summary>
      <canvas
        className={c.canvas}
        width={320}
        height={160}
        aria-label={tr("canvas")}
        ref={canvas}
        onPointerDown={draw}
        onPointerMove={draw}
        onPointerUp={finish}
        onPointerCancel={finish}
      />
      <button
        type="button"
        onClick={() => {
          canvas.current?.getContext("2d")?.clearRect(0, 0, 320, 160);
          onChange(null);
        }}
      >
        {tr("clearDrawing")}
      </button>
    </details>
  );
}

type Records = ReturnType<typeof useRecords>;
function Compose({
  kind,
  records,
  members,
  items,
}: {
  kind: m.MessageKind;
  records: Records;
  members: PanelProps["members"];
  items: RecordItem[];
}) {
  const { language } = useLanguage();
  const tr = panelCopy(language);

  const item = records.editing;
  const initial = item ? m.readSketch(item.extra) : null;
  const [draft, set] = useState<m.MessageDraft>(() =>
    item
      ? {
          kind,
          title: item.title,
          body: item.body,
          memberId: item.memberId,
          date: item.date,
          pollOptions: m.readPollOptions(item.extra).join("\n"),
          pinned: item.extra.pinned === true,
          sketch: initial,
        }
      : { ...m.emptyMessageDraft(kind), date: todayIso() },
  );
  const [theme, choose] = useState(
    item ? themeForItem(item).id : WORLD_THEMES[0].id,
  );
  const patch = (values: Partial<m.MessageDraft>) =>
    set({ ...draft, ...values });
  function submit() {
    if (
      kind === "poll" &&
      item &&
      !m.canEditPoll(
        item,
        items.find((entry) => entry.id === item.id),
      )
    ) {
      return tr("pollConflict");
    }
    const error = m.validateMessageDraft(draft, language)[0];
    if (error) return error;
    const input = m.buildMessageInput(draft);
    if (kind === "letter") input.extra = { theme };
    return input;
  }
  return (
    <Editor
      title={item ? tr("editMessage") : tr(add[kind])}
      records={records}
      submit={submit}
    >
      <label>
        {kind === "poll" ? tr("question") : tr("title")}
        <input
          required
          maxLength={200}
          value={draft.title}
          onChange={(e) => patch({ title: e.target.value })}
        />
      </label>
      {kind !== "poll" && kind !== "board" && (
        <MemberField
          members={members}
          label={tr("to")}
          required={kind === "conditional"}
          value={draft.memberId}
          onChange={(memberId) => patch({ memberId })}
        />
      )}
      {kind === "letter" && (
        <label>
          {tr("envelope")}
          <select value={theme} onChange={(e) => choose(e.target.value)}>
            {WORLD_THEMES.map((t) => (
              <option key={t.id} value={t.id}>
                {tr(t.label)}
              </option>
            ))}
          </select>
        </label>
      )}
      <label>
        {kind === "poll" ? tr("context") : tr("message")}
        <textarea
          maxLength={20000}
          rows={4}
          value={draft.body}
          onChange={(e) => patch({ body: e.target.value })}
        />
      </label>
      {kind === "poll" && (
        <label>
          {tr("optionsHint")}
          <textarea
            rows={4}
            maxLength={968}
            value={draft.pollOptions}
            onChange={(e) => patch({ pollOptions: e.target.value })}
          />
        </label>
      )}
      {kind === "board" && (
        <>
          <Sketch initial={initial} onChange={(sketch) => patch({ sketch })} />
          <label className={s.check}>
            <input
              type="checkbox"
              checked={draft.pinned}
              onChange={(e) => patch({ pinned: e.target.checked })}
            />
            {tr("pinTop")}
          </label>
        </>
      )}
      <small>{tr(hints[kind])}</small>
    </Editor>
  );
}

function Poll({ item, records }: { item: RecordItem; records: Records }) {
  const { language } = useLanguage();
  const tr = panelCopy(language);

  const votes = m.readPollVotes(item.extra);
  return (
    <div className={s.stack}>
      {m.readPollOptions(item.extra).map((option, index) => {
        const percent = m.pollPercent(votes, option);
        return (
          <button
            key={index}
            disabled={records.pending}
            className={c.vote}
            style={{
              backgroundImage:
                "linear-gradient(to right, hsl(var(--primary) / .16) " +
                percent +
                "%, transparent " +
                percent +
                "%)",
            }}
            onClick={() =>
              void records.patch(item, m.applyPollVote(item.extra, option))
            }
          >
            <span>{option}</span>
            <span>{percent}%</span>
          </button>
        );
      })}
      <small aria-live="polite">
        {tr("votes")} {m.pollTotal(votes)}
      </small>
    </div>
  );
}
export default function Messages(props: PanelProps) {
  const { language } = useLanguage();
  const tr = panelCopy(language);

  const [kind, change] = useState<m.MessageKind>("letter");
  const records = useRecords(props);
  const items = m.sortMessages(
    m.filterMessages(props.items, kind, props.frontIds),
  );
  const hidden =
    kind === "conditional"
      ? m.splitVisibleMessages(props.items, props.frontIds)
          .hiddenConditionalCount
      : 0;
  return (
    <Section
      title={tr("mailbox")}
      kind={kind}
      options={panelLabels(labels, language)}
      change={change}
      add={tr(add[kind])}
      unavailable={kind === "conditional" && !props.members.length}
      records={records}
    >
      {kind === "conditional" && !props.members.length && (
        <Link href="/members/new">{tr("addRecipient")}</Link>
      )}
      {items.length === 0 ? (
        <div className={s.empty}>
          {kind === "letter" && <Stationery />}

          <p>{tr(hints[kind])}</p>
        </div>
      ) : kind === "letter" || kind === "conditional" || kind === "poll" ? (
        <p className={s.muted}>{tr(hints[kind])}</p>
      ) : null}
      {hidden > 0 && (
        <p className={s.muted}>
          {tr("waiting")} {hidden}
        </p>
      )}
      <div className={s.grid}>
        {items.map((item) => {
          const sketch = kind === "board" ? m.readSketch(item.extra) : null;
          const meta = [
            item.memberId
              ? tr("to") +
                " " +
                memberName(props.members, item.memberId, language)
              : tr("everyone"),
            m.formatMessageDate(item.date, language),
          ]
            .filter(Boolean)
            .join(" · ");
          const body = (
            <>
              {item.body && <p>{item.body}</p>}
              {sketch && (
                <div
                  role="img"
                  aria-label={tr("drawing") + " " + item.title}
                  className={c.drawing}
                  style={{ backgroundImage: "url(" + sketch + ")" }}
                />
              )}
              {kind === "poll" && <Poll item={item} records={records} />}
              <Actions
                item={item}
                records={records}
                locked={
                  kind === "poll" &&
                  m.pollTotal(m.readPollVotes(item.extra)) > 0
                }
              >
                {kind === "board" && (
                  <button
                    disabled={records.pending}
                    onClick={() =>
                      void records.patch(item, { pinned: !item.extra.pinned })
                    }
                  >
                    <Pin size={16} />
                    {item.extra.pinned ? tr("unpin") : tr("pin")}
                  </button>
                )}
              </Actions>
            </>
          );
          return kind === "letter" ? (
            <details
              key={item.id}
              className={c.envelope}
              style={themeStyle(themeForItem(item))}
            >
              <summary>
                <StampIcon />
                <strong>{item.title}</strong>
                <span>{meta}</span>
                <ChevronDown size={18} aria-hidden className={c.arrow} />
              </summary>
              <div className={s.stack}>{body}</div>
            </details>
          ) : (
            <article className={s.card} key={item.id}>
              <small>
                {item.extra.pinned === true ? tr("pinned") + " " : ""}
                {meta}
              </small>
              <h3>{item.title}</h3>
              {body}
            </article>
          );
        })}
      </div>
      {records.editing !== undefined && (
        <Compose
          records={records}
          kind={kind}
          members={props.members}
          items={items}
        />
      )}
    </Section>
  );
}
