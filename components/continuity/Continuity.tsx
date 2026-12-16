"use client";

import { useRef, useState } from "react";
import { ArrowLeft, CalendarDays, EyeOff, HeartHandshake, Mail, Orbit, ShieldCheck, Sun } from "lucide-react";
import useSWR, { SWRConfig } from "swr";
import { TabPage } from "@/components/layout/TabPage";
import { LocalizedLink as Link } from "@/components/navigation/LocalizedLink";
import { swrKeys } from "@/lib/swr";
import { useHidePreviews } from "@/lib/use-hide-previews";
import { daySources, saveRecord, readPanel, SessionChanged, RecordConflict, type HistorySource, type NoteSource } from "./ContinuityLogic";
import { isTrashed, markTrashed, parsePrivacyPreferences, partitionTrashed } from "./PrivacyLogic";
import type { PanelMember, PanelProps, RecordItem } from "./types";
import QuickNote from "./QuickNote";
import Today from "./Today";
import Privacy from "./Privacy";
import Care from "./Care";
import Worlds from "./Worlds";
import Messages from "./Messages";
import Organize from "./Organize";
import styles from "./Continuity.module.css";

const panels = [
  { name: "Hoje", icon: Sun, view: Today },
  { name: "Recados", icon: Mail, view: Messages },
  { name: "Organizar", icon: CalendarDays, view: Organize },
  { name: "Cuidado", icon: HeartHandshake, view: Care },
  { name: "Mundos", icon: Orbit, view: Worlds },
  { name: "Privacidade", icon: ShieldCheck, view: Privacy },
];

export default function Continuity({ systemId }: { systemId: string }) {
  // A fresh cache per visit keeps sensitive entries out of the app's persistent cache.
  return <SWRConfig value={{ provider: () => new Map(), keepPreviousData: false }}>
    <Workspace systemId={systemId} />
  </SWRConfig>;
}

function Workspace({ systemId }: { systemId: string }) {
  const [selected, select] = useState(0);
  const mask = useRef<HTMLDialogElement>(null);
  const hide = useHidePreviews();
  const [changed, setChanged] = useState(false);
  const apiFetcher = <T,>(path: string) => readPanel<T>(systemId, path);
  const records = useSWR<{ items: RecordItem[] }>("/api/continuity", apiFetcher);
  const members = useSWR<{ data: PanelMember[] }>(swrKeys.members, apiFetcher);
  const front = useSWR<{ memberIds: string[] } | null>(swrKeys.front, apiFetcher);
  const history = useSWR<HistorySource[]>(selected === 0 ? swrKeys.frontHistory : null, apiFetcher);
  const notes = useSWR<NoteSource[]>(!hide && selected === 0 ? swrKeys.notes : null, apiFetcher);
  const items = records.data?.items ?? [];
  const { active } = partitionTrashed(items);
  const preferences = parsePrivacyPreferences(active);
  const people = members.data?.data ?? [];
  const { view: Panel, name } = panels[selected];
  const sources = selected === 0 ? daySources(notes.data ?? [], history.data ?? [], people, hide) : [];
  const failed = [records, members, front, history, notes].filter(source => source.error);

  async function write(method: Parameters<typeof saveRecord>[1], input: Parameters<typeof saveRecord>[2]) {
    const original = method === "PATCH" ? items.find(item => item.id === input.id) : null;
    const payload = original?.kind === "poll" ? { ...input, expectedUpdatedAt: original.updatedAt } : input;
    const saved = await saveRecord(systemId, method, payload).catch(async error => {
      if (error instanceof SessionChanged) setChanged(true);
      if (error instanceof RecordConflict) await records.mutate().catch(() => undefined);
      throw error;
    });
    const id = saved?.id ?? input.id;
    await records.mutate(current => {
      const other = (current?.items ?? []).filter(item => item.id !== id);
      return { items: saved ? [saved, ...other] : other };
    }, { revalidate: false });
    void records.mutate();
  }

  if (changed || failed.some(source => source.error instanceof SessionChanged)) {
    return <TabPage className="mx-auto max-w-md p-6 pt-20">
      <p role="alert">A conta mudou ou a sessão terminou. Abra a página novamente.</p>
      <button className="mt-4 min-h-12 font-semibold" onClick={() => window.location.reload()}>Recarregar</button>
    </TabPage>;
  }

  const props: PanelProps = {
    items: Panel === Privacy ? items : active.concat(sources),
    members: people,
    frontIds: front.data?.memberIds ?? [],
    create: input => write("POST", input),
    update: (id, input) => write("PATCH", { ...input, id }),
    remove: async id => {
      const item = items.find(entry => entry.id === id);
      if (!item) throw new Error("Registro indisponível.");
      if (Panel === Privacy && isTrashed(item)) {
        await write("DELETE", { id });
      } else {
        await write("PATCH", { id, extra: markTrashed(item).extra });
      }
    },
  };

  return (
    <TabPage busy={records.isLoading} className="solara-tab-page mx-auto w-full max-w-5xl px-4 pb-6 pt-[max(2rem,var(--safe-top))] sm:px-6 sm:pt-10 lg:px-10">
      <header className={styles.header}>
        <Link href="/" aria-label="Voltar ao início"><ArrowLeft size={22}/></Link>
        <h1>Continuidade</h1>
        <button aria-label="Ocultar tela" title="Ocultar tela" onClick={() => mask.current?.showModal()}><EyeOff size={21}/></button>
      </header>
      <dialog className={styles.mask} aria-label="Tela em pausa" ref={mask}>
        <form method="dialog"><button>Voltar</button></form>
      </dialog>
      <nav aria-label="Continuidade" className={styles.navigation}>
        {panels.map(({name: label, icon: Icon}, index) =>
          <button key={label} type="button" onClick={() => select(index)}
            aria-current={index === selected ? "page" : undefined}>
            <Icon aria-hidden="true" size={19} strokeWidth={1.8}/>{label}
          </button>
        )}
      </nav>
      <QuickNote systemId={systemId} refresh={() => void records.mutate()} />
      {failed.length > 0 && <div role="alert" className={styles.error}>
        {records.error ? "Não foi possível abrir a Continuidade." : "Alguns dados do sistema não carregaram."}
        <button onClick={() => failed.forEach(source => void source.mutate())}>Tentar novamente</button>
      </div>}
      {!records.error && !records.data && <p role="status">Carregando registros…</p>}
      {records.data && !records.error &&
        <section aria-label={name} className={styles.content} data-calm={preferences.lowStim}>
          <Panel {...props} />
        </section>}
    </TabPage>
  );
}
