import { describe, expect, it } from 'vitest';
import { frontSignalId, frontSystemId, acceptFrontEvent } from '../front-signal';

describe('front notifications', () => {
  it('replaces per friendship and leaves ordinary notifications alone', () => {
    const id = frontSignalId('sol', 'viewer');
    expect(frontSystemId(id)).toBe('sol');
    expect(frontSystemId('ordinary')).toBeUndefined();
    expect(frontSystemId('front:../admin:viewer')).toBeUndefined();
    expect(id).not.toBe(frontSignalId('sol', 'other'));
    expect(id).not.toBe(frontSignalId('moon', 'viewer'));
  });

  it('ignores replays and older events while allowing another change from the same friend', () => {
    const seen = new Map<string, number>();
    const id = frontSignalId('sol', 'viewer');
    const first = new Date(100).toISOString();
    expect(acceptFrontEvent(seen, id, first)).toBe(true);
    expect(acceptFrontEvent(seen, id, first)).toBe(false);
    expect(acceptFrontEvent(seen, id, new Date(90).toISOString())).toBe(false);
    expect(acceptFrontEvent(seen, id, new Date(110).toISOString())).toBe(true);
  });
});
