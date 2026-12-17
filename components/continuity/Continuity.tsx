"use client";

import { useLanguage } from "@/components/providers/LanguageProvider";
import { todayCopy } from "./today-i18n";

import { useEffect, useRef, useState } from "react";
import { ArrowLeft, EyeOff } from "lucide-react";
import useSWR, { SWRConfig } from "swr";
import { TabPage } from "@/components/layout/TabPage";
import { LocalizedLink as Link } from "@/components/navigation/LocalizedLink";
import { previousAppPath } from "@/components/navigation/browser-history";
import { useBackHandler } from "@/components/navigation/useBackHandler";
import { useLocalizedRouter } from "@/components/navigation/useLocalizedRouter";
import { swrKeys } from "@/lib/swr";
import { useHidePreviews } from "@/lib/use-hide-previews";
import {
  daySources,
  saveRecord,
  readPanel,
  SessionChanged,
  RecordConflict,
  type HistorySource,
  type NoteSource,
} from "./ContinuityLogic";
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

export default function Continuity({ systemId }: { systemId: string }) {
  // A fresh cache per visit keeps sensitive entries out of the app's persistent cache.
  return (
    <SWRConfig value={{ provider: () => new Map(), keepPreviousData: false }}>
      <Workspace systemId={systemId} />
    </SWRConfig>
  );
}

function Workspace({ systemId }: { systemId: string }) {
  const { language } = useLanguage();
  const c = todayCopy[language];
  const panels = [
    { name: c.today, view: Today },
    { name: c.messages, view: Messages },
    { name: c.organize, view: Organize },
    { name: c.care, view: Care },
    { name: c.worlds, view: Worlds },
    { name: c.privacy, view: Privacy },
  ];
  const [selected, select] = useState(0);
  const mask = useRef<HTMLDialogElement>(null);
  const router = useLocalizedRouter();
  const [needsBackFallback, setNeedsBackFallback] = useState(false);
  useEffect(() => {
    setNeedsBackFallback(previousAppPath() === null);
  }, []);
  useBackHandler(needsBackFallback, () => router.replace("/"));
  const hide = useHidePreviews();
  const [changed, setChanged] = useState(false);
  const apiFetcher = <T,>(path: string) => readPanel<T>(systemId, path, language);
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
  const sources =
    selected === 0 ? daySources(notes.data ?? [], history.data ?? [], people, hide, language) : [];
  const failed = [records, members, front, history, notes].filter((source) => source.error);

  async function write(
    method: Parameters<typeof saveRecord>[1],
    input: Parameters<typeof saveRecord>[2],
  ) {
    const original = method === "PATCH" ? items.find((item) => item.id === input.id) : null;
    const payload =
      original?.kind === "poll" ? { ...input, expectedUpdatedAt: original.updatedAt } : input;
    const saved = await saveRecord(systemId, method, payload, language).catch(async (error) => {
      if (error instanceof SessionChanged) setChanged(true);
      if (error instanceof RecordConflict) await records.mutate().catch(() => undefined);
      throw error;
    });
    const id = saved?.id ?? input.id;
    await records.mutate(
      (current) => {
        const other = (current?.items ?? []).filter((item) => item.id !== id);
        return { items: saved ? [saved, ...other] : other };
      },
      { revalidate: false },
    );
    void records.mutate();
  }

  if (changed || failed.some((source) => source.error instanceof SessionChanged)) {
    return (
      <TabPage className="mx-auto max-w-md p-6 pt-20">
        <p role="alert">{c.changed}</p>
        <button className="mt-4 min-h-12 font-semibold" onClick={() => window.location.reload()}>
          {c.reload}
        </button>
      </TabPage>
    );
  }

  const props: PanelProps = {
    items: Panel === Privacy ? items : active.concat(sources),
    members: people,
    frontIds: front.data?.memberIds ?? [],
    create: (input) => write("POST", input),
    update: (id, input) => write("PATCH", { ...input, id }),
    remove: async (id) => {
      const item = items.find((entry) => entry.id === id);
      if (!item) throw new Error(c.unavailable);
      if (Panel === Privacy && isTrashed(item)) {
        await write("DELETE", { id });
      } else {
        await write("PATCH", { id, extra: markTrashed(item).extra });
      }
    },
  };

  return (
    <TabPage
      busy={records.isLoading}
      className="solara-tab-page mx-auto w-full max-w-5xl px-4 pb-6 pt-[max(1rem,var(--safe-top))] sm:px-6 sm:pt-8 lg:px-10"
    >
      <header className={styles.header}>
        <Link href="/" aria-label={c.home}>
          <ArrowLeft size={22} />
        </Link>
        <h1>{c.continuity}</h1>
        <QuickNote systemId={systemId} refresh={() => void records.mutate()} />
        <button aria-label={c.hide} title={c.hide} onClick={() => mask.current?.showModal()}>
          <EyeOff size={21} />
        </button>
      </header>
      <dialog className={styles.mask} aria-label={c.paused} ref={mask}>
        <form method="dialog">
          <button>{c.back}</button>
        </form>
      </dialog>
      <nav aria-label={c.continuity} className={styles.navigation}>
        {panels.map(({ name: label }, index) => (
          <button
            key={label}
            type="button"
            onClick={() => select(index)}
            aria-current={index === selected ? "page" : undefined}
          >
            <span>{label}</span>
          </button>
        ))}
      </nav>
      {failed.length > 0 && (
        <div role="alert" className={styles.error}>
          {records.error ? c.loadFailed : c.missingData}
          <button onClick={() => failed.forEach((source) => void source.mutate())}>{c.retry}</button>
        </div>
      )}
      {!records.error && !records.data && <p role="status">{c.loading}</p>}
      {records.data && !records.error && (
        <section aria-label={name} className={styles.content} data-calm={preferences.lowStim}>
          <Panel {...props} />
        </section>
      )}
    </TabPage>
  );
}
