import { safeParseMemberIds } from './front';

// Queries use the same descending (startedAt, id) order as GET /api/front.
export function indexLatestFronts<T extends { systemId: string }>(rows: T[]) {
  const latest = new Map<string, T>();
  for (const row of rows) {
    if (!latest.has(row.systemId)) latest.set(row.systemId, row);
  }
  return latest;
}

export function visibleFrontMembers<T extends { id: string }>(memberIds: string, shared: T[]): T[] {
  const byId = new Map(shared.map(member => [member.id, member]));
  return safeParseMemberIds(memberIds)
    .map(id => byId.get(id))
    .filter((member): member is T => member !== undefined);
}
