import type { Language } from "./i18n";

const manifests: Record<Language, string> = {
  "pt-BR": "/manifest.json",
  en: "/manifest.en.json",
  es: "/manifest.es.json",
};

export function manifestForLanguage(language: Language) {
  return manifests[language];
}
