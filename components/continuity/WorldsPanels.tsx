"use client";

import {
  useState,
  useEffect,
  useRef,
  useId,
  type ReactNode,
  type FormEvent,
} from "react";
import {
  Plus,
  Pencil,
  Trash2,
  X,
  ChevronDown,
  type LucideIcon,
} from "lucide-react";
import type { PanelProps, RecordItem, ItemInput } from "./types";
import s from "./WorldsPanels.module.css";

export function useRecords({ create, update, remove }: PanelProps) {
  const [editing, setEditing] = useState<RecordItem | null>();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [status, setStatus] = useState("");
  async function run(action: () => Promise<void>, message: string) {
    if (pending) return;
    setError("");
    setStatus("");
    setPending(true);
    try {
      await action();
      setEditing(undefined);
      setStatus(message);
    } catch (cause) {
      setError(
        cause instanceof Error && cause.name === "Error" && cause.message
          ? cause.message
          : "Não conseguimos salvar. Confira a conexão e tente de novo.",
      );
    } finally {
      setPending(false);
    }
  }
  return {
    editing,
    pending,
    error,
    status,
    open: (item: RecordItem | null) => {
      setError("");
      setStatus("");
      setEditing(item);
    },
    close: () => {
      if (!pending) {
        setEditing(undefined);
        setError("");
      }
    },
    save: (input: ItemInput) =>
      run(
        () => (editing ? update(editing.id, input) : create(input)),
        "Tudo salvo.",
      ),
    patch: (item: RecordItem, extra: RecordItem["extra"]) =>
      run(
        () => update(item.id, { extra: { ...item.extra, ...extra } }),
        "Alteração salva.",
      ),
    trash: (item: RecordItem) => {
      if (window.confirm("Mover “" + item.title + "” para a lixeira?"))
        void run(
          () => remove(item.id),
          "Item na lixeira. Você pode recuperar em Privacidade.",
        );
    },
  };
}
type Records = ReturnType<typeof useRecords>;

export function Section<K extends string>({
  title,
  subtitle,
  icon: Icon,
  kind,
  change,
  options,
  add,
  unavailable,
  records,
  children,
}: {
  title: string;
  subtitle: string;
  icon: LucideIcon;
  kind: K;
  change: (kind: K) => void;
  options: Record<K, string>;
  add: string;
  unavailable?: boolean;
  records: Records;
  children: ReactNode;
}) {
  return (
    <section className={s.root}>
      <header className={s.heading}>
        <Icon aria-hidden size={28} />
        <div>
          <h2>{title}</h2>
          <p>{subtitle}</p>
        </div>
      </header>
      <div className={s.tools}>
        <div className={s.picker}>
          <select
            aria-label={"Seção de " + title}
            value={kind}
            onChange={(e) => change(e.target.value as K)}
          >
            {Object.keys(options).map((k) => (
              <option value={k} key={k}>
                {options[k as K]}
              </option>
            ))}
          </select>
          <ChevronDown aria-hidden size={18} />
        </div>
        {!unavailable && (
          <button
            type="button"
            className={s.primary}
            disabled={records.pending}
            onClick={() => records.open(null)}
          >
            <Plus size={18} aria-hidden />
            {add}
          </button>
        )}
      </div>
      {records.editing === undefined && records.error && (
        <p role="alert">{records.error}</p>
      )}
      <span role="status" className="sr-only">
        {records.status}
      </span>
      {children}
    </section>
  );
}
export function Actions({
  item,
  records,
  locked = false,
  children,
}: {
  item: RecordItem;
  records: Records;
  locked?: boolean;
  children?: ReactNode;
}) {
  return (
    <footer className={s.actions}>
      {children}
      {!locked && (
        <button
          disabled={records.pending}
          onClick={() => records.open(item)}
          aria-label={"Editar " + item.title}
        >
          <Pencil aria-hidden size={17} />
        </button>
      )}
      <button
        disabled={records.pending}
        onClick={() => records.trash(item)}
        aria-label={"Mover " + item.title + " para a lixeira"}
      >
        <Trash2 aria-hidden size={17} />
      </button>
    </footer>
  );
}
export function MemberField({
  members,
  value,
  onChange,
  label,
  required = false,
}: {
  members: PanelProps["members"];
  value: string | null;
  onChange: (v: string | null) => void;
  label: string;
  required?: boolean;
}) {
  return (
    <label>
      {label}
      <select
        value={value ?? ""}
        required={required}
        onChange={(e) => onChange(e.target.value || null)}
      >
        <option value="">
          {required ? "Escolha um membro" : "Todo o sistema"}
        </option>
        {members.map((m) => (
          <option key={m.id} value={m.id}>
            {m.name}
          </option>
        ))}
      </select>
    </label>
  );
}
export function Editor({
  records,
  title,
  children,
  submit,
}: {
  records: Records;
  title: string;
  children: ReactNode;
  submit: () => ItemInput | string;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const id = useId();
  const [error, setError] = useState("");
  useEffect(() => {
    const node = dialog.current;
    node?.showModal();
    return () => node?.close();
  }, []);
  function save(e: FormEvent) {
    e.preventDefault();
    setError("");
    const input = submit();
    if (typeof input === "string") {
      setError(input);
      return;
    }
    void records.save(input);
  }
  return (
    <dialog
      className={s.dialog}
      ref={dialog}
      aria-labelledby={id}
      onCancel={(e) => {
        e.preventDefault();
        records.close();
      }}
    >
      <form onSubmit={save}>
        <header>
          <h3 id={id}>{title}</h3>
          <button
            type="button"
            aria-label="Fechar"
            disabled={records.pending}
            onClick={records.close}
          >
            <X size={22} aria-hidden />
          </button>
        </header>
        <fieldset disabled={records.pending}>{children}</fieldset>
        {(error || records.error) && (
          <p role="alert">{error || records.error}</p>
        )}
        <button type="submit" className={s.primary} disabled={records.pending}>
          {records.pending ? "Salvando…" : "Salvar"}
        </button>
      </form>
    </dialog>
  );
}
