import { describe, expect, it } from 'vitest';
import {
  frontOwnerId,
  liveFrontFromParts,
  parseMemberIds,
  presentFriendFrontRow,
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

describe('presentFriendFrontRow', () => {
  const stored = {
    type: 'friend_front_changed',
    title: 'Sol ended their front',
    body: 'They are not listing anyone in front right now.',
    data: { ownerSystemId: 'own1', event: 'ended', visibleFrontCount: 0 },
  };

  it('presents the CURRENT front, not the stored snapshot', () => {
    const presented = presentFriendFrontRow(stored, {
      ownerName: 'Sol',
      active: true,
      visibleNames: ['Ana', 'Bia'],
    });
    expect(presented.title).toBe('Sol updated their front');
    expect(presented.body).toBe('Ana, Bia are in front.');
    expect(presented.data).toEqual({ ownerSystemId: 'own1', event: 'ended', visibleFrontCount: 2 });
    // Stored row object is left untouched (read-time presentation only).
    expect(stored.title).toBe('Sol ended their front');
  });

  it('uses singular agreement for one visible member', () => {
    const presented = presentFriendFrontRow(stored, {
      ownerName: 'Sol',
      active: true,
      visibleNames: ['Ana'],
    });
    expect(presented.body).toBe('Ana is in front.');
    expect(presented.data?.visibleFrontCount).toBe(1);
  });

  it('falls back to the generic body when nobody is visible to this recipient', () => {
    const presented = presentFriendFrontRow(stored, {
      ownerName: 'Sol',
      active: true,
      visibleNames: [],
    });
    expect(presented.title).toBe('Sol updated their front');
    expect(presented.body).toBe('Their front changed.');
    expect(presented.data?.visibleFrontCount).toBe(0);
  });

  it('presents an ended front when the owner has no active entry', () => {
    const presented = presentFriendFrontRow(
      { type: 'friend_front_changed', title: 'x', body: 'y', data: { ownerSystemId: 'own1', visibleFrontCount: 3 } },
      { ownerName: 'Sol', active: false, visibleNames: [] },
    );
    expect(presented.title).toBe('Sol ended their front');
    expect(presented.body).toBe('They are not listing anyone in front right now.');
    expect(presented.data?.visibleFrontCount).toBe(0);
  });

  it('does not invent visibleFrontCount when the stored data lacks the key', () => {
    const presented = presentFriendFrontRow(
      { type: 'friend_front_changed', title: 'x', body: 'y', data: { ownerSystemId: 'own1' } },
      { ownerName: 'Sol', active: true, visibleNames: ['Ana'] },
    );
    expect(presented.data).toEqual({ ownerSystemId: 'own1' });
  });
});

describe('frontOwnerId', () => {
  it('prefers the actor column and falls back to data.ownerSystemId', () => {
    expect(frontOwnerId({ actorSystemId: 'a1', data: { ownerSystemId: 'a2' } })).toBe('a1');
    expect(frontOwnerId({ actorSystemId: null, data: { ownerSystemId: 'a2' } })).toBe('a2');
    expect(frontOwnerId({ actorSystemId: null, data: null })).toBeNull();
    expect(frontOwnerId({ actorSystemId: null, data: { ownerSystemId: 42 } })).toBeNull();
  });
});
