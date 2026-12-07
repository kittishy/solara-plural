import { expect, it } from "vitest";
import { interpolate, translations, type Language } from "@/lib/i18n";

it.each([
  ["en", "Remove Júlia from front"],
  ["pt-BR", "Remover Júlia da frente"],
  ["es", "Quitar a Júlia del frente"],
] as const)("names the member in the %s remove action", (language: Language, expected) => {
  expect(interpolate(translations[language].front.removeNamedMember, { name: "Júlia" })).toBe(expected);
});
