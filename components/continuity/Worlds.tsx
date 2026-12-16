"use client";

import { LocalizedLink as Link } from "@/components/navigation/LocalizedLink";
import { useState } from "react";
import {
  Sparkles,
  Hourglass,
  Sprout,
  BookHeart,
  Orbit,
  Camera,
  Home,
  Stars,
  type LucideIcon,
} from "lucide-react";
import type { PanelProps, RecordItem } from "./types";
import * as w from "./Worlds.helpers";
import { todayIso } from "./continuity-format";
import {
  Actions,
  Editor,
  MemberField,
  Section,
  useRecords,
} from "./WorldsPanels";
import { Constellation, Garden, Blossom } from "./WorldsArt";
import s from "./WorldsPanels.module.css";
import c from "./Worlds.module.css";

type Kind = w.WorldKind;
type Records = ReturnType<typeof useRecords>;
const labels: Record<Kind, string> = {
  relationship: "Constelação",
  profile: "Perfis",
  garden: "Jardim",
  space: "Espaços",
  memory: "Memórias",
  capsule: "Cápsulas",
  year: "Nosso ano",
};
const add: Record<Kind, string> = {
  relationship: "Criar laço",
  profile: "Criar perfil",
  garden: "Plantar",
  space: "Criar espaço",
  memory: "Guardar",
  capsule: "Escrever",
  year: "Registrar",
};
const icons: Record<Kind, LucideIcon> = {
  relationship: Orbit,
  profile: BookHeart,
  garden: Sprout,
  space: Home,
  memory: Camera,
  capsule: Hourglass,
  year: Stars,
};
const hints: Record<Kind, string> = {
  relationship:
    "Toque em uma estrela para conhecer o espaço de um membro. Crie laços para ligar as estrelas.",
  profile:
    "Monte uma página com seus interesses, formas de se comunicar e história.",
  garden:
    "Plante uma flor com uma mensagem. O jardim fica aqui mesmo quando vocês saem.",
  space:
    "Crie um cantinho com sua cor, objetos favoritos e um link para uma música ou imagem.",
  memory: "Guarde um momento, uma foto ou uma conquista de vocês.",
  capsule:
    "A mensagem fica fechada nesta tela até a data escolhida. Os dados continuam acessíveis na conta.",
  year: "Escolha o que vocês querem lembrar deste ano.",
};
function Compose({
  kind,
  records,
  members,
  selected,
  year,
}: {
  kind: Kind;
  records: Records;
  members: w.Member[];
  selected: string;
  year: number;
}) {
  const item = records.editing;
  const extra = item?.extra ?? {};
  const [member, choose] = useState<string | null>(
    item ? item.memberId : selected || null,
  );
  const [other, setOther] = useState(
    w.extraStringArray(extra, "members").find((id) => id !== member) ?? "",
  );
  const [theme, pickTheme] = useState(w.themeForItem({ extra }).id);
  const [flower, pickFlower] = useState(w.flowerKind(extra.flower));
  const [color, pickColor] = useState(w.extraString(extra, "color", "rose"));
  const [data, set] = useState({
    title: item?.title ?? "",
    body: item?.body ?? "",
    date: item?.date ?? (kind === "memory" ? todayIso() : ""),
    link: w.extraString(extra, "link"),
    interests: w.extraString(extra, "interests"),
    contact: w.extraString(extra, "contact"),
    history: w.extraString(extra, "history"),
    objects: w.extraString(extra, "objects"),
    highlights: w.extraString(extra, "highlights"),
    year: String(extra.year ?? year),
  });
  const text = (key: keyof typeof data, label: string, maxLength = 1000) => (
    <label>
      {label}
      <textarea
        rows={3}
        maxLength={maxLength}
        value={data[key]}
        onChange={(e) => set({ ...data, [key]: e.target.value })}
      />
    </label>
  );
  function submit() {
    if (!data.title.trim()) return "Escolha um título para salvar.";
    if (kind === "relationship" && (!other || !member || member === other))
      return "Escolha dois membros diferentes.";
    if (
      kind === "capsule" &&
      (!data.body.trim() || (!item && data.date <= todayIso()))
    )
      return "Escreva a carta e escolha uma data futura.";
    const link = w.safeExternalHref(data.link);
    if (data.link.trim() && !link)
      return "Escolha um link http ou https sem credenciais.";
    const payload = {
      relationship: { members: [member, other] },
      garden: { flower, color },
      year: { year: Number(data.year), highlights: data.highlights },
      profile: {
        theme,
        interests: data.interests,
        contact: data.contact,
        history: data.history,
        link,
      },
      space: { theme, objects: data.objects, link },
      capsule: { revealAt: data.date },
      memory: { link, theme },
    }[kind];
    return {
      kind,
      memberId: member,
      title: data.title.trim(),
      body: data.body.trim(),
      date: data.date || null,
      extra: payload,
    };
  }
  return (
    <Editor
      records={records}
      title={(item ? "Editar" : "Novo registro") + " · " + labels[kind]}
      submit={submit}
    >
      <label>
        {kind === "relationship" ? "Nome do laço" : "Título"}
        <input
          value={data.title}
          required
          maxLength={200}
          onChange={(e) => set({ ...data, title: e.target.value })}
        />
      </label>
      {kind !== "year" && (
        <MemberField
          label={
            kind === "relationship"
              ? "Entre"
              : kind === "capsule"
                ? "Para"
                : "De quem?"
          }
          members={members}
          value={member}
          required={kind === "relationship" || kind === "profile"}
          onChange={(value) => {
            choose(value);
            if (value === other) setOther("");
          }}
        />
      )}
      {kind === "relationship" && (
        <MemberField
          label="E"
          members={members.filter((m) => m.id !== member)}
          value={other}
          onChange={(id) => setOther(id || "")}
          required
        />
      )}
      {kind === "garden" && (
        <>
          <Blossom flower={flower} color={color} />
          <label>
            Planta
            <select
              value={flower}
              onChange={(e) => pickFlower(w.flowerKind(e.target.value))}
            >
              {w.FLOWER_KINDS.map((f) => (
                <option key={f.id} value={f.id}>
                  {f.label}
                </option>
              ))}
            </select>
          </label>
          <label>
            Cor
            <select value={color} onChange={(e) => pickColor(e.target.value)}>
              {w.FLOWER_COLORS.map((f) => (
                <option key={f.id} value={f.id}>
                  {f.label}
                </option>
              ))}
            </select>
          </label>
        </>
      )}
      {kind === "year" && (
        <>
          <label>
            Ano
            <input
              type="number"
              required
              min="1900"
              max="2100"
              value={data.year}
              onChange={(e) => set({ ...data, year: e.target.value })}
            />
          </label>
          {text("highlights", "Destaques, um por linha")}
        </>
      )}
      {kind === "profile" && (
        <>
          {text("interests", "Interesses favoritos")}
          {text("contact", "Como conversar comigo")}
          {text(
            "history",
            "Minha história e nomes anteriores (opcional)",
            3000,
          )}
        </>
      )}
      {kind === "space" && text("objects", "Objetos e detalhes deste lugar")}
      {(kind === "capsule" || kind === "memory") && (
        <label>
          {kind === "memory" ? "Data da lembrança" : "Abrir em"}
          <input
            type="date"
            required
            value={data.date}
            onChange={(e) => set({ ...data, date: e.target.value })}
          />
        </label>
      )}
      {["profile", "memory", "space"].includes(kind) && (
        <>
          <label>
            Tema
            <select value={theme} onChange={(e) => pickTheme(e.target.value)}>
              {w.WORLD_THEMES.map((t) => (
                <option value={t.id} key={t.id}>
                  {t.label}
                </option>
              ))}
            </select>
          </label>
          <label>
            Link para foto ou música (opcional)
            <input
              type="url"
              maxLength={1800}
              value={data.link}
              onChange={(e) => set({ ...data, link: e.target.value })}
            />
          </label>
        </>
      )}
      {text(
        "body",
        kind === "capsule" ? "Carta para o futuro" : "Mensagem",
        20000,
      )}
      <small>
        {kind === "capsule"
          ? hints.capsule
          : "Este registro fica visível para todo o sistema."}
      </small>
    </Editor>
  );
}

export default function Worlds(props: PanelProps) {
  const [kind, setKind] = useState<Kind>("relationship");
  const [selected, select] = useState("");
  const [year, chooseYear] = useState(new Date().getFullYear());
  const records = useRecords(props);
  const all = props.items.filter((item) => w.isWorldKind(item.kind));
  const items = w.sortItemsByDateDesc(
    all.filter(
      (item) =>
        item.kind === kind &&
        (kind !== "year" || w.getItemYear(item) === year) &&
        (!selected || kind !== "profile" || item.memberId === selected),
    ),
  );
  const members = w.orderMembersByFront(props.members, props.frontIds);
  const Icon = icons[kind];
  const summary = kind === "year" ? w.buildYearSummary(all, year) : null;
  const later = kind === "capsule";
  const pick = (id: string) => {
    select(id);
    setKind("profile");
  };
  function renderItem(item: RecordItem) {
    const { extra } = item;
    const href = w.safeExternalHref(extra.link);
    const people =
      kind === "relationship"
        ? w
            .extraStringArray(extra, "members")
            .map((id) => w.memberName(members, id))
            .join(" + ")
        : item.memberId
          ? w.memberName(members, item.memberId)
          : "Todo o sistema";
    const sealed =
      later && w.capsuleState(item, Date.parse(todayIso())) === "sealed";
    const date = w.formatDateLong(item.date);
    const themed = ["profile", "memory", "space"].includes(kind);
    return (
      <article key={item.id} className={s.card} id={"registro-" + item.id}>
        <header
          style={themed ? w.themeStyle(w.themeForItem(item)) : undefined}
          className={themed ? c.paper : s.stack}
        >
          {kind === "garden" && (
            <Blossom
              flower={w.flowerKind(extra.flower)}
              color={w.flowerColor(extra.color)}
            />
          )}
          <span>{people}</span>
          <h3>{item.title}</h3>
          {date && (
            <span>
              {sealed ? "Abrir em " : ""}
              {date}
            </span>
          )}
        </header>
        {!sealed && (
          <>
            {item.body &&
              (later ? (
                <details>
                  <summary>Ler carta</summary>
                  <p>{item.body}</p>
                </details>
              ) : (
                <p>{item.body}</p>
              ))}
            {Object.entries({
              interests: "Interesses",
              contact: "Como conversar comigo",
              history: "Minha história",
              objects: "Neste espaço",
              highlights: "Destaques",
            }).map(
              ([key, label]) =>
                w.extraString(extra, key) && (
                  <div key={key}>
                    <strong>{label}</strong>
                    <p>{w.extraString(extra, key)}</p>
                  </div>
                ),
            )}
            {href && (
              <a href={href} target="_blank" rel="noopener noreferrer">
                Abrir {w.linkHostname(href)}
              </a>
            )}
          </>
        )}
        <Actions item={item} records={records} locked={sealed} />
      </article>
    );
  }
  return (
    <Section
      title="Mundos"
      subtitle="Histórias, vínculos e lugares de vocês."
      icon={Sparkles}
      kind={kind}
      options={labels}
      add={add[kind]}
      unavailable={
        (kind === "relationship" && members.length < 2) ||
        (kind === "profile" && !members.length)
      }
      change={(k) => {
        select("");
        setKind(k);
      }}
      records={records}
    >
      {kind === "relationship" && (
        <Constellation
          members={members}
          relationships={items}
          frontIds={props.frontIds}
          select={pick}
        />
      )}
      {kind === "garden" && <Garden items={items} />}
      {kind === "profile" && (
        <div className={s.row}>
          <div className={s.picker}>
            <select
              aria-label="Filtrar perfis"
              value={selected}
              onChange={(e) => select(e.target.value)}
            >
              <option value="">Todos os perfis</option>
              {members.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.name}
                </option>
              ))}
            </select>
          </div>
          {selected && (
            <Link href={"/members/" + encodeURIComponent(selected)}>
              Ver membro
            </Link>
          )}
        </div>
      )}
      {summary && (
        <div className={s.card}>
          <label>
            Ano
            <select
              value={year}
              onChange={(e) => chooseYear(Number(e.target.value))}
            >
              {w.availableYears(all, new Date().getFullYear()).map((y) => (
                <option key={y}>{y}</option>
              ))}
            </select>
          </label>
          {summary.moments.length > 0 && (
            <>
              <h3>Nosso ano em lembranças</h3>
              <ul>
                {summary.moments.map((m) => (
                  <li key={m.id}>
                    {w.KIND_LABELS[m.kind]} · {m.title}
                  </li>
                ))}
              </ul>
            </>
          )}
        </div>
      )}
      {items.length || kind === "garden" || kind === "relationship" ? (
        <p className={s.muted}>{hints[kind]}</p>
      ) : (
        <div className={s.empty}>
          <Icon size={32} aria-hidden />
          <p>{hints[kind]}</p>
        </div>
      )}
      {((kind === "relationship" && members.length < 2) ||
        (kind === "profile" && !members.length)) && (
        <div className={s.stack}>
          <p>
            {kind === "relationship"
              ? "São necessários dois membros para criar um laço."
              : "Adicione um membro para personalizar o perfil."}
          </p>
          <Link href="/members/new">Adicionar membro</Link>
        </div>
      )}
      <div className={s.grid}>{items.map(renderItem)}</div>
      {records.editing !== undefined && (
        <Compose
          year={year}
          selected={selected}
          kind={kind}
          records={records}
          members={members}
        />
      )}
    </Section>
  );
}
