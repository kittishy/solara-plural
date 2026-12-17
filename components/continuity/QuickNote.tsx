"use client";

import { useLanguage } from "@/components/providers/LanguageProvider";
import { todayCopy } from "./today-i18n";

import { useCallback, useEffect, useRef, useState } from "react";
import { NotebookPen } from "lucide-react";
import { formatLocalDayKey } from "./TodayLogic";
import { syncDraft, type Draft } from "./draft";
import styles from "./Continuity.module.css";

export default function QuickNote({ systemId, refresh }: { systemId: string; refresh: () => void }) {
  const { language } = useLanguage();
  const c = todayCopy[language];
  const messages = {
    idle: "",
    sending: c.sending,
    waiting: c.waiting,
    retry: c.retryNote,
    account: c.account,
    saved: c.saved,
  };
  const [body, setBody] = useState("");
  const [status, setStatus] = useState<keyof typeof messages>("idle");
  const pending = useRef<Draft | null>(null);
  const sending = useRef(false);
  const send = useCallback(async () => {
    const draft = pending.current;
    if (!draft || sending.current) return;
    if (!navigator.onLine) {
      setStatus("waiting");
      return;
    }
    sending.current = true;
    setStatus("sending");
    const result = await syncDraft(draft);
    sending.current = false;
    setStatus(result);
    if (result === "saved") {
      pending.current = null;
      setBody("");
      refresh();
    }
  }, [refresh]);

  useEffect(() => {
    if (!body) return;
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener("online", send);
    window.addEventListener("beforeunload", warn);
    return () => {
      window.removeEventListener("online", send);
      window.removeEventListener("beforeunload", warn);
    };
  }, [body, send]);

  return (
    <details className={styles.draft}>
      <summary aria-label={body ? c.quickNote + " " + c.draft : c.quickNote} title={c.quickNote}>
        <NotebookPen size={19} aria-hidden="true" />
        <span>{c.quickNote}</span>
        {body && <i aria-hidden="true" />}
      </summary>
      <div className={styles.editor}>
        <p>{c.draftInfo}</p>
        <textarea
          aria-label={c.quickNote}
          rows={3}
          maxLength={4000}
          value={body}
          readOnly={status !== "idle" && status !== "saved"}
          onChange={(event) => {
            setStatus("idle");
            setBody(event.target.value);
          }}
        />
        <button
          type="button"
          disabled={!body.trim() || status === "sending"}
          onClick={() => {
            pending.current ??= {
              systemId,
              id: crypto.randomUUID(),
              date: formatLocalDayKey(new Date()),
              language,
              body: body.trim(),
            };
            void send();
          }}
        >
          {status === "retry" || status === "account" || status === "waiting" ? c.retry : c.saveNote}
        </button>
        {body && status !== "sending" && (
          <button
            type="button"
            onClick={() => {
              if (!window.confirm(c.confirmDiscard)) return;
              pending.current = null;
              setBody("");
              setStatus("idle");
            }}
          >
            {c.discard}
          </button>
        )}
        <p role="status">{messages[status]}</p>
      </div>
    </details>
  );
}
