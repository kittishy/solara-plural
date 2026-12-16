import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import fallback from "@/public/manifest.json";
import { manifestForLanguage } from "@/lib/pwa-manifest";

describe("localized PWA manifest", () => {
  it.each([
    ["pt-BR", "Continuidade"],
    ["en", "Continuity"],
    ["es", "Continuidad"],
  ] as const)("keeps the same install identity and launches for %s", (language, title) => {
    const path = manifestForLanguage(language);
    const file: typeof fallback = JSON.parse(readFileSync("public" + path, "utf8"));
    expect(file).toMatchObject({
      id: fallback.id, start_url: fallback.start_url, scope: fallback.scope,
      lang: language, icons: fallback.icons,
    });
    expect(file.shortcuts.map(s => s.url)).toEqual(fallback.shortcuts.map(s => s.url));
    expect(file.shortcuts.map(s => s.icons)).toEqual(fallback.shortcuts.map(s => s.icons));
    expect(file.shortcuts.find(s => s.url === "/continuity?source=shortcut")?.name).toBe(title);
  });

  it("keeps the original static fallback", () => {
    expect(manifestForLanguage("pt-BR")).toBe("/manifest.json");
    expect(fallback.shortcuts[2].name).toBe("Notificações");
  });
});
