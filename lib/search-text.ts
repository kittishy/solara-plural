const latinAccentMarks = new RegExp("(\\p{Script=Latin})\\p{M}+", "gu");

export function normalizeSearchText(value?: string | null): string {
  return (value ?? "")
    .normalize("NFD")
    .replace(latinAccentMarks, "$1")
    .normalize("NFC")
    .toLowerCase()
    .trim()
    .replace(/\s+/g, " ");
}
