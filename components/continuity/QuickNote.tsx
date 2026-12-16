"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { NotebookPen } from "lucide-react";
import { formatLocalDayKey } from "./TodayLogic";
import { syncDraft, type Draft } from "./draft";
import styles from "./Continuity.module.css";

const messages = {
  idle: "",
  sending: "Confirmando a conta e salvando…",
  waiting: "Sem conexão. Vamos tentar salvar quando a internet voltar.",
  retry: "Não foi possível confirmar o envio. Tente novamente.",
  account: "A conta mudou. Entre na conta original para salvar esta nota.",
  saved: "Nota salva em Hoje.",
};

export default function QuickNote({ systemId, refresh }: { systemId: string; refresh: () => void }) {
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
      <summary><NotebookPen size={18} aria-hidden="true"/>Nota rápida {body && "· rascunho"}</summary>
      <p>Sem internet, a nota fica só nesta página até a conexão voltar. Sair ou recarregar antes de sincronizar apaga o rascunho.</p>
      <textarea aria-label="Nota rápida" rows={3} maxLength={4000} value={body}
        readOnly={status !== "idle" && status !== "saved"}
        onChange={event => { setStatus("idle"); setBody(event.target.value); }} />
      <button type="button" disabled={!body.trim() || status === "sending"} onClick={() => {
        pending.current ??= { systemId, id: crypto.randomUUID(), date: formatLocalDayKey(new Date()), body: body.trim() };
        void send();
      }}>{status === "retry" || status === "account" || status === "waiting" ? "Tentar novamente" : "Salvar nota"}</button>
      {body && status !== "sending" && <button type="button" onClick={() => {
        if (!window.confirm("Descartar este rascunho?")) return;
        pending.current = null;
        setBody("");
        setStatus("idle");
      }}>Descartar</button>}
      <p role="status">{messages[status]}</p>
    </details>
  );
}
