import { describe, expect, it } from 'vitest';
import { indexLatestFronts, visibleFrontMembers } from '../friend-front';

describe('friend front snapshots', () => {
  it('keeps the first active row per friend in descending query order', () => {
    const current = { systemId: 'friend', memberIds: '["e","a","hidden","b","d","c"]' };
    const other = { systemId: 'other', memberIds: '["x"]' };
    const stale = { systemId: 'friend', memberIds: '["a","b"]' };
    const fronts = indexLatestFronts([current, other, stale]);
    expect(fronts.get('friend')).toBe(current);
    expect(fronts.get('other')).toBe(other);
    const shared = ['a', 'b', 'c', 'd', 'e', 'f'].map(id => ({ id }));
    expect(visibleFrontMembers(fronts.get('friend')!.memberIds, shared).map(m => m.id))
      .toEqual(['e', 'a', 'b', 'd', 'c']);
  });

  it('never fills a hidden or corrupt snapshot from shared members', () => {
    for (const ids of ['["hidden"]', '[]', 'bad']) {
      expect(visibleFrontMembers(ids, [{ id: 'a' }])).toEqual([]);
    }
  });
});
