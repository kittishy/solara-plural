import { normalizeSearchText } from "@/lib/search-text";

export type ReviewedMember = { id: string; name: string };

type SearchableMember = ReviewedMember & {
  pronouns?: string | null;
  role?: string | null;
  tags?: string[];
};

export function filterMembers<T extends SearchableMember>(rows: T[], search: string) {
  const query = normalizeSearchText(search);
  if (!query) return rows;
  return rows.filter((row) =>
    [row.name, row.pronouns, row.role, ...(row.tags ?? [])].some(
      (value) => normalizeSearchText(value).includes(query)
    )
  );
}

export function selectedVisible<T extends ReviewedMember>(ids: Set<string>, visible: T[]) {
  return visible.filter(row => ids.has(row.id));
}

export function toggleVisible(ids: Set<string>, visible: ReviewedMember[]) {
  const all = visible.every(row => ids.has(row.id));
  return new Set(all ? [] : visible.map(row => row.id));
}

export function sameSelection(before: ReviewedMember[], after: ReviewedMember[]) {
  return before.length > 0 && before.length === after.length &&
    before.every((row, i) => row.id === after[i].id && row.name === after[i].name);
}
