"use client";

import { ThemeProvider as NextThemesProvider } from "next-themes";
import type { ThemeProviderProps } from "next-themes";
import { createContext, useState } from "react";
import type { MemberTheme } from "@/lib/member-theme";

export const FrontAppearance = createContext<(value?: MemberTheme) => void>(() => {});

export function ThemeProvider({ children, ...props }: ThemeProviderProps) {
  const [override, setOverride] = useState<MemberTheme>();
  return (
    <NextThemesProvider {...props} forcedTheme={props.forcedTheme ?? override}>
      <FrontAppearance.Provider value={setOverride}>{children}</FrontAppearance.Provider>
    </NextThemesProvider>
  );
}
