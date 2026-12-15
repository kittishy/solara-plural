import { describe, expect, it } from 'vitest';
import {
  liveFrontFromParts,
  parseMemberIds,
  formatFront,
} from '@/lib/notifications/front-list-presentation';

describe('parseMemberIds', () => {
  it('parses a JSON array of strings', () => {
    expect(parseMemberIds('["a","b"]')).toEqual(['a', 'b']);
  });

  it('ignores non-string entries and malformed payloads', () => {
    expect(parseMemberIds('[1,"a",null]')).toEqual([]);
    expect(parseMemberIds('not json')).toEqual([]);
    expect(parseMemberIds('{"a":1}')).toEqual([]);
  });
});

describe('liveFrontFromParts', () => {
  it('keeps live-front order, filters by visibility and drops empty names', () => {
    const live = liveFrontFromParts({
      ownerName: 'Sol',
      activeEntryMemberIds: ['m2', 'm1', 'm3', 'm4'],
      visibleMemberIds: new Set(['m1', 'm2', 'm4']),
      nameById: new Map([
        ['m1', 'Ana'],
        ['m2', ''],
        ['m3', 'Hidden'],
        ['m4', 'Bia'],
      ]),
    });
    expect(live).toEqual({ ownerName: 'Sol', active: true, visibleNames: ['Ana', 'Bia'] });
  });

  it('is inactive when there is no active entry', () => {
    const live = liveFrontFromParts({
      ownerName: 'Sol',
      activeEntryMemberIds: null,
      visibleMemberIds: new Set(['m1']),
      nameById: new Map([['m1', 'Ana']]),
    });
    expect(live).toEqual({ ownerName: 'Sol', active: false, visibleNames: [] });
  });
});

describe('formatFront', () => {
  it('shows the complete permitted front without a sentence or a count', () => {
    const visibleNames = ['Ana', 'Bia', 'Clara', 'Dani', 'Eli'];
    expect(formatFront({ ownerName: 'Sol', active: true, visibleNames }))
      .toEqual({ title: 'Front \u00b7 Sol', body: 'Ana, Bia, Clara, Dani, Eli' });
  });

  it('distinguishes a private front from an ended one', () => {
    const live = { ownerName: 'Sol', active: true, visibleNames: [] };
    expect(formatFront(live).body).toBe('Their front changed.');
    expect(formatFront({ ...live, active: false }).body).toBe('No one in front.');
  });
});
