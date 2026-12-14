import { describe, expect, it } from 'vitest';
import { formatFrontEntry, safeParseMemberIds } from '../front';
import type { FrontEntry } from '../db/schema';

function entry(memberIds: string): FrontEntry {
  return {
    id: 'entry-1',
    systemId: 'sys-1',
    memberIds,
    memberTiers: null,
    note: null,
    startedAt: new Date('2026-01-01T00:00:00Z'),
    endedAt: null,
    createdAt: new Date('2026-01-01T00:00:00Z'),
  } as FrontEntry;
}

describe('front memberIds parsing against corrupt stored rows', () => {
  it('safeParseMemberIds returns [] for malformed payloads', () => {
    expect(safeParseMemberIds('not-json')).toEqual([]);
    expect(safeParseMemberIds('["a",123]')).toEqual([]);
    expect(safeParseMemberIds('')).toEqual([]);
    expect(safeParseMemberIds('{"a":1}')).toEqual([]);
    expect(safeParseMemberIds('["a","b"]')).toEqual(['a', 'b']);
  });

  it('formatFrontEntry does not throw on a corrupt memberIds row', () => {
    expect(() => formatFrontEntry(entry('not-json'))).not.toThrow();
    expect(formatFrontEntry(entry('not-json')).memberIds).toEqual([]);
    expect(formatFrontEntry(entry('["a",123]')).memberIds).toEqual([]);
    expect(formatFrontEntry(entry('["a","b"]')).memberIds).toEqual(['a', 'b']);
  });
});
