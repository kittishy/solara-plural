"use client";
import { useEffect } from "react";
import { useTheme } from "next-themes";
import {
  readStoredCustomTheme,
  applyCustomTheme,
  clearCustomTheme,
  isCustomTheme,
  readStoredSolaraAppearance,
  applySolaraAppearance,
} from "@/lib/theme";

export function ThemeRuntime() {
  const { forcedTheme } = useTheme();
  useEffect(() => {
    const colors = readStoredCustomTheme();

    if (!forcedTheme && isCustomTheme(colors)) {
      applyCustomTheme(colors);
    } else {
      // No customization: make sure stale inline overrides never linger so
      // the light/dark palettes from globals.css are the source of truth.
      clearCustomTheme();
    }

    const appearance = readStoredSolaraAppearance();
    applySolaraAppearance(appearance);
  }, [forcedTheme]);

  return null;
}
