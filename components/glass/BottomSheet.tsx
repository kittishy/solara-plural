"use client";

import { useEffect, useRef } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { X } from "lucide-react";
import { cn } from "@/lib/utils";
import { haptic } from "@/lib/haptics";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { useBackHandler } from "@/components/navigation/useBackHandler";

interface BottomSheetProps {
  open: boolean;
  onClose: () => void;
  title?: string;
  children: React.ReactNode;
  className?: string;
}

export function BottomSheet({
  open,
  onClose,
  title,
  children,
  className,
}: BottomSheetProps) {
  const { t } = useLanguage();
  const openerRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    if (open) haptic("medium");
  }, [open]);

  useBackHandler(open, onClose);

  return (
    <Dialog.Root open={open} onOpenChange={(nextOpen) => { if (!nextOpen) onClose(); }}>
      <Dialog.Portal>
        <div className="fixed inset-0 z-[60] flex items-end sm:items-center justify-center">
          <Dialog.Overlay className="solara-sheet-backdrop absolute inset-0 bg-black/30 backdrop-blur-sm animate-fade-in" />
          <Dialog.Content
            aria-modal="true"
            aria-describedby={undefined}
            className={cn(
              "relative w-full sm:max-w-md mx-auto sm:mb-0 rounded-t-ios-2xl sm:rounded-ios-2xl",
              "bg-[var(--ios-bg-secondary)] shadow-ios-lg dark:shadow-ios-dark",
              "animate-slide-up max-h-[90vh] overflow-hidden flex flex-col",
              "safe-bottom outline-none",
              className
            )}
            onOpenAutoFocus={() => {
              const activeElement = document.activeElement;
              openerRef.current = activeElement instanceof HTMLElement ? activeElement : null;
            }}
            onCloseAutoFocus={(event) => {
              event.preventDefault();
              const opener = openerRef.current;
              openerRef.current = null;
              // Some sheets open from app state and do not have a Radix trigger.
              if (opener?.isConnected && document.activeElement === document.body) {
                opener.focus({ preventScroll: true });
              }
            }}
          >
            <div aria-hidden="true" className="flex justify-center pt-2 pb-1 sm:hidden">
              <div className="w-9 h-1 rounded-full bg-border" />
            </div>

            {title ? (
              <div className="flex items-center justify-between px-4 py-3 border-b border-border/50">
                <Dialog.Title className="text-headline font-semibold text-foreground">
                  {title}
                </Dialog.Title>
                <Dialog.Close
                  className="w-11 h-11 rounded-full bg-secondary flex items-center justify-center ios-press"
                  aria-label={t("common.close")}
                >
                  <X size={16} aria-hidden="true" />
                </Dialog.Close>
              </div>
            ) : (
              <Dialog.Title className="sr-only">{t("common.dialog")}</Dialog.Title>
            )}

            <div className="flex-1 overflow-y-auto p-4">{children}</div>
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
