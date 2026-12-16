"use client";

import { useEffect, useState } from "react";
import { useLanguage } from "./LanguageProvider";
import type { Language } from "@/lib/i18n";
import { manifestForLanguage } from "@/lib/pwa-manifest";

// React hoists this link into the head. Use the same cookie on SSR and hydration,
// then follow the active route even when the root layout persists across switches.
export function LocalizedManifest({ initialLanguage }: { initialLanguage: Language }) {
  const { language } = useLanguage();
  const [mounted, setMounted] = useState(false);
  useEffect(() => setMounted(true), []);
  return <link rel="manifest" href={manifestForLanguage(mounted ? language : initialLanguage)} />;
}
