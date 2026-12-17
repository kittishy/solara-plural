"use client";

import { BackLink } from "@/components/navigation/BackLink";
import { cn } from "@/lib/utils";

interface NavBarProps {
  title?: string;
  backHref?: string;
  backLabel?: string;
  right?: React.ReactNode;
  transparent?: boolean;
  className?: string;
}

export function NavBar({
  title,
  backHref,
  backLabel,
  right,
  transparent = false,
  className,
}: NavBarProps) {
  return (
    <header
      className={cn(
        "sticky top-0 z-40 flex items-center min-h-12 pl-[max(1rem,var(--safe-left))] pr-[max(1rem,var(--safe-right))] pt-[var(--safe-top)] box-content",
        !transparent && "border-b border-border bg-[var(--ios-bg)]",
        className
      )}
    >
      <div className="flex-1 flex items-center">
        {backHref && (
          <BackLink href={backHref === "back" ? "/" : backHref} label={backLabel} />
        )}
      </div>

      {title && (
        <h1 className="text-headline font-semibold text-foreground absolute left-1/2 -translate-x-1/2">
          {title}
        </h1>
      )}

      <div className="flex-1 flex items-center justify-end">{right}</div>
    </header>
  );
}

interface LargeTitleProps {
  children: React.ReactNode;
  className?: string;
}

export function LargeTitle({ children, className }: LargeTitleProps) {
  return (
    <h1
      className={cn(
        "large-title text-foreground px-4 pt-2 pb-3",
        className
      )}
    >
      {children}
    </h1>
  );
}
