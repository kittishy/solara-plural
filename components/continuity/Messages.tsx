"use client";
import { useRef, useState, useEffect, type PointerEvent } from "react";
import { Heart, Mail, MailOpen, Pin, Vote, Bell } from "lucide-react";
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
  letter: "Cartas",
  board: "Mural",
  poll: "Enquetes",
  thanks: "Gratidão",
  conditional: "Ao entrar no front",
};
const icons = {
  letter: MailOpen,
  board: Pin,
  poll: Vote,
  thanks: Heart,
  conditional: Bell,
};
const add = {
  letter: "Nova carta",
  board: "Novo aviso",
  poll: "Criar enquete",
  thanks: "Agradecer",
  conditional: "Criar recado",
};
const hints = {
  letter:
    "Escreva para alguém do sistema. Todos que usam esta conta podem ler as cartas.",
  board: "Deixe um aviso para todos, com um desenho se quiser.",
  poll: "Cada toque registra um voto sem guardar o nome de quem votou. É possível votar mais de uma vez.",
  thanks: "Guarde aqui um gesto que fez diferença no dia.",
  conditional:
    "O recado aparece nesta lista quando o destinatário estiver no front. Todos com acesso à conta podem consultar os dados.",
};

function Sketch({
  initial,
  onChange,
}: {
  initial: string | null;
  onChange: (s: string | null) => void;
}) {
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
      <summary>Desenhar no aviso</summary>
      <canvas
        className={c.canvas}
        width={320}
        height={160}
        aria-label="Área para desenhar com toque ou mouse"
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
        Apagar desenho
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
      return "A enquete mudou. Feche esta edição para conferir os votos atuais.";
    }
    const error = m.validateMessageDraft(draft)[0];
    if (error) return error;
    const input = m.buildMessageInput(draft);
    if (kind === "letter") input.extra = { theme };
    return input;
  }
  return (
    <Editor
      title={item ? "Editar mensagem" : add[kind]}
      records={records}
      submit={submit}
    >
      <label>
        {kind === "poll" ? "Pergunta" : "Título"}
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
          label="Para"
          required={kind === "conditional"}
          value={draft.memberId}
          onChange={(memberId) => patch({ memberId })}
        />
      )}
      {kind === "letter" && (
        <label>
          Cor do envelope
          <select value={theme} onChange={(e) => choose(e.target.value)}>
            {WORLD_THEMES.map((t) => (
              <option key={t.id} value={t.id}>
                {t.label}
              </option>
            ))}
          </select>
        </label>
      )}
      <label>
        {kind === "poll" ? "Contexto (opcional)" : "Mensagem"}
        <textarea
          maxLength={20000}
          rows={4}
          value={draft.body}
          onChange={(e) => patch({ body: e.target.value })}
        />
      </label>
      {kind === "poll" && (
        <label>
          Opções, uma por linha (2 a 8)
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
            Fixar no topo
          </label>
        </>
      )}
      <small>{hints[kind]}</small>
    </Editor>
  );
}

function Poll({ item, records }: { item: RecordItem; records: Records }) {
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
        Votos sem identificação · {m.pollTotal(votes)}
      </small>
    </div>
  );
}
export default function Messages(props: PanelProps) {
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
  const Icon = icons[kind];
  return (
    <Section
      title="Correio interno"
      subtitle="Um espaço compartilhado por todo o sistema."
      icon={Mail}
      kind={kind}
      options={labels}
      change={change}
      add={add[kind]}
      unavailable={kind === "conditional" && !props.members.length}
      records={records}
    >
      {kind === "conditional" && !props.members.length && (
        <Link href="/members/new">
          Adicionar destinatário à lista de membros
        </Link>
      )}
      {items.length === 0 ? (
        <div className={s.empty}>
          {kind === "letter" ? <Stationery /> : <Icon size={30} aria-hidden />}
          <h3>{labels[kind]}</h3>
          <p>{hints[kind]}</p>
        </div>
      ) : (
        <p className={s.muted}>{hints[kind]}</p>
      )}
      {hidden > 0 && (
        <p className={s.muted}>
          Aguardando o destinatário entrar no front · {hidden}
        </p>
      )}
      <div className={s.grid}>
        {items.map((item) => {
          const sketch = kind === "board" ? m.readSketch(item.extra) : null;
          const meta = [
            item.memberId
              ? "Para " + memberName(props.members, item.memberId)
              : "Todo o sistema",
            m.formatMessageDate(item.date),
          ]
            .filter(Boolean)
            .join(" · ");
          const body = (
            <>
              {item.body && <p>{item.body}</p>}
              {sketch && (
                <div
                  role="img"
                  aria-label={"Desenho de " + item.title}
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
                    {item.extra.pinned ? "Desafixar" : "Fixar"}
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
                <Mail size={24} aria-hidden />
                <strong>{item.title}</strong>
                <span>{meta}</span>
              </summary>
              <div className={s.stack}>{body}</div>
            </details>
          ) : (
            <article className={s.card} key={item.id}>
              <small>
                {item.extra.pinned === true ? "Fixado · " : ""}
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
