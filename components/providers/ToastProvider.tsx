"use client";

import {
  createContext,
  useCallback,
  useContext,
  useId,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { AlertCircle, CheckCircle2, Info, X } from "lucide-react";
import { useLanguage } from "@/components/providers/LanguageProvider";

// Lightweight, dependency-free toast for transient action feedback (e.g. a
// failed save). Notification pushes use the separate NotificationToast at the
// top of the screen; these action toasts sit just above the tab bar so the two
// never collide.

export type ToastType = "error" | "success" | "info";

type ToastItem = {
  id: number;
  message: string;
  type: ToastType;
};

type ToastContextValue = {
  showToast: (message: string, type?: ToastType) => void;
};

const ToastContext = createContext<ToastContextValue | null>(null);

const TOAST_TTL_MS = 4_000;
const MAX_VISIBLE = 3;

const ICONS: Record<ToastType, typeof AlertCircle> = {
  error: AlertCircle,
  success: CheckCircle2,
  info: Info,
};

const ACCENTS: Record<ToastType, string> = {
  error: "var(--ios-red, #ff3b30)",
  success: "var(--ios-green, #34c759)",
  info: "var(--ios-blue)",
};

export function ToastProvider({ children }: { children: ReactNode }) {
  const { t } = useLanguage();
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const [announcements, setAnnouncements] = useState<{
    polite?: ToastItem;
    assertive?: ToastItem;
  }>({});
  const idPrefix = useId();
  const nextId = useRef(1);

  const dismiss = useCallback((id: number) => {
    setToasts((prev) => prev.filter((toast) => toast.id !== id));
    setAnnouncements((previous) => {
      if (previous.polite?.id === id) return { ...previous, polite: undefined };
      if (previous.assertive?.id === id) return { ...previous, assertive: undefined };
      return previous;
    });
  }, []);

  const showToast = useCallback((message: string, type: ToastType = "error") => {
    const trimmed = message?.trim();
    if (!trimmed) return;
    const toast = { id: nextId.current++, message: trimmed, type };
    const priority = type === "error" ? "assertive" : "polite";
    setToasts((prev) => [...prev, toast].slice(-MAX_VISIBLE));
    setAnnouncements((previous) => ({ ...previous, [priority]: toast }));
    window.setTimeout(() => dismiss(toast.id), TOAST_TTL_MS);
  }, [dismiss]);

  return (
    <ToastContext.Provider value={{ showToast }}>
      {children}
      <div className="sr-only" aria-live="polite" aria-atomic="true">
        {announcements.polite && <span key={announcements.polite.id}>{announcements.polite.message}</span>}
      </div>
      <div className="sr-only" aria-live="assertive" aria-atomic="true">
        {announcements.assertive && <span key={announcements.assertive.id}>{announcements.assertive.message}</span>}
      </div>
      {toasts.length > 0 && (
        <div
          className="fixed left-1/2 -translate-x-1/2 z-[70] flex flex-col gap-2 pointer-events-none w-[min(420px,calc(100%-1.5rem))]"
          style={{ bottom: "calc(env(safe-area-inset-bottom,0px) + 92px)" }}
        >
          {toasts.map((toast) => {
            const Icon = ICONS[toast.type];
            const messageId = `${idPrefix}-toast-${toast.id}`;
            return (
              <div
                key={toast.id}
                className="flex items-center gap-3 pl-4 pr-1.5 py-1.5 rounded-ios-xl animate-fade-in w-full"
                style={{
                  background: "var(--tabbar-bg)",
                  backdropFilter: "blur(40px) saturate(200%)",
                  WebkitBackdropFilter: "blur(40px) saturate(200%)",
                  border: "1px solid var(--tabbar-border)",
                  boxShadow: "0 8px 32px rgba(0,0,0,0.18)",
                }}
              >
                <Icon size={18} aria-hidden="true" className="flex-shrink-0" style={{ color: ACCENTS[toast.type] }} />
                <p id={messageId} className="flex-1 min-w-0 py-1.5 text-subheadline font-medium text-foreground">
                  {toast.message}
                </p>
                <button
                  type="button"
                  onClick={() => dismiss(toast.id)}
                  aria-label={t("common.close")}
                  aria-describedby={messageId}
                  className="pointer-events-auto flex w-11 h-11 shrink-0 items-center justify-center rounded-full text-muted-foreground hover:text-foreground ios-press"
                >
                  <X size={16} aria-hidden="true" />
                </button>
              </div>
            );
          })}
        </div>
      )}
    </ToastContext.Provider>
  );
}

export function useToast(): ToastContextValue {
  const ctx = useContext(ToastContext);
  if (!ctx) throw new Error("useToast must be used inside <ToastProvider>");
  return ctx;
}
